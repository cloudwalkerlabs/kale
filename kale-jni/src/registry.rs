use jni::{
    Env,
    errors::{Error, Result},
    objects::{JClass, JClassLoader},
    refs::{Auto, IntoAuto, LoaderContext, Reference, Weak},
    strings::JNIStr,
};
use std::{
    any::{Any, TypeId},
    sync::{Arc, Condvar, Mutex},
    thread::{self, ThreadId},
};

/// A typed binding produced by [`crate::declare_java_access!`] that can be
/// cached weakly in a [`LoaderRegistry`].
pub trait JavaBinding: Sized + Send + Sync + 'static {
    /// Binary Java class name (for example `io.cloudwalkerlabs.kale.KaleLayout`).
    const CLASS_NAME: &'static JNIStr;

    /// Construct a weak binding around an already resolved class reference.
    fn from_class(env: &mut Env<'_>, class: &JClass<'_>) -> Result<Self>;

    /// Resolve the class through `loader`.
    fn load(env: &mut Env<'_>, loader: &LoaderContext<'_, '_>) -> Result<Self> {
        let class = loader.load_class(env, Self::CLASS_NAME, false)?.auto();
        Self::from_class(env, &class)
    }

    /// Upgrade the weak class reference for the current JNI frame.
    fn class<'local>(&self, env: &mut Env<'local>) -> Result<Auto<'local, JClass<'local>>>;
}

enum BucketKey {
    Bootstrap,
    Loader(Weak<JClassLoader<'static>>),
}

struct BindingEntry {
    type_id: TypeId,
    binding: Arc<dyn Any + Send + Sync>,
    class: Weak<JClass<'static>>,
    natives_registered: bool,
}

struct LoaderBucket {
    key: BucketKey,
    entries: Vec<BindingEntry>,
}

// A class can be reached through several delegating loaders. Share registration
// state across those buckets, and keep it alive while a callback is in progress.
struct Registration {
    class: Weak<JClass<'static>>,
    state: Mutex<RegistrationState>,
    finished: Condvar,
}

#[derive(Clone, Copy)]
enum RegistrationState {
    Pending,
    Running(ThreadId),
    Complete,
}

impl Registration {
    fn run(&self, register: impl FnOnce() -> Result<()>) -> Result<()> {
        let current = thread::current().id();
        let mut state = self.state.lock().unwrap();
        loop {
            match *state {
                RegistrationState::Complete => return Ok(()),
                RegistrationState::Running(owner) if owner == current => {
                    return Err(Error::IllegalMonitorState);
                }
                RegistrationState::Running(_) => {
                    state = self.finished.wait(state).unwrap();
                }
                RegistrationState::Pending => break,
            }
        }
        *state = RegistrationState::Running(current);
        drop(state);

        // A failed or unwinding callback must let another caller retry.
        let mut guard = RegistrationGuard(self, RegistrationState::Pending);
        register()?;
        guard.1 = RegistrationState::Complete;
        Ok(())
    }
}

struct RegistrationGuard<'a>(&'a Registration, RegistrationState);

impl Drop for RegistrationGuard<'_> {
    fn drop(&mut self) {
        *self.0.state.lock().unwrap() = self.1;
        self.0.finished.notify_all();
    }
}

/// Loader-scoped cache of weak [`JavaBinding`]s.
///
/// The registry holds only weak references to class loaders and loaded classes,
/// so neither prevents garbage collection once the host drops its references.
/// Native methods registered through [`Self::get_with_natives`] are installed
/// once for each distinct loaded class identity before the binding is used.
pub struct LoaderRegistry {
    buckets: Mutex<Vec<LoaderBucket>>,
    registrations: Mutex<Vec<Arc<Registration>>>,
}

impl Default for LoaderRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl LoaderRegistry {
    pub const fn new() -> Self {
        Self {
            buckets: Mutex::new(Vec::new()),
            registrations: Mutex::new(Vec::new()),
        }
    }

    /// Resolve and weakly cache `B` under `loader`.
    pub fn get<B: JavaBinding>(
        &self,
        env: &mut Env<'_>,
        loader: &LoaderContext<'_, '_>,
    ) -> Result<Arc<B>> {
        self.get_inner(
            env,
            loader,
            None::<fn(&mut Env<'_>, &JClass<'_>) -> Result<()>>,
        )
    }

    /// Resolve and weakly cache `B` under `loader`, running `register_natives`
    /// once for each distinct live `JClass` identity before returning.
    /// Concurrent callers wait for registration. A failed registration can be
    /// retried. Reentering registration of the same class on the registering
    /// thread returns [`Error::IllegalMonitorState`].
    pub fn get_with_natives<B: JavaBinding>(
        &self,
        env: &mut Env<'_>,
        loader: &LoaderContext<'_, '_>,
        register_natives: impl FnOnce(&mut Env<'_>, &JClass<'_>) -> Result<()>,
    ) -> Result<Arc<B>> {
        self.get_inner(env, loader, Some(register_natives))
    }

    /// Cache an already resolved `class` under its defining class loader,
    /// running `register_natives` if this class identity has not been
    /// registered yet.
    pub fn register_class<B: JavaBinding>(
        &self,
        env: &mut Env<'_>,
        class: &JClass<'_>,
        register_natives: Option<impl FnOnce(&mut Env<'_>, &JClass<'_>) -> Result<()>>,
    ) -> Result<Arc<B>> {
        let loader = class.get_class_loader(env)?.auto();
        let target_loader = (!loader.is_null()).then_some(&*loader);
        self.publish_class(env, target_loader, class, register_natives)
    }

    /// Remove any entries whose weak class or class-loader references have been
    /// collected.
    pub fn prune(&self, env: &mut Env<'_>) -> Result<()> {
        prune_buckets(env, &mut self.buckets.lock().unwrap())?;
        prune_registrations(env, &mut self.registrations.lock().unwrap())
    }

    fn get_inner<B: JavaBinding>(
        &self,
        env: &mut Env<'_>,
        loader: &LoaderContext<'_, '_>,
        register_natives: Option<impl FnOnce(&mut Env<'_>, &JClass<'_>) -> Result<()>>,
    ) -> Result<Arc<B>> {
        // Only an explicit loader identifies a stable lookup context. Both
        // None and FromObject consult the thread context loader first.
        let LoaderContext::Loader(explicit) = loader else {
            let class = loader.load_class(env, B::CLASS_NAME, false)?.auto();
            return self.register_class(env, &class, register_natives);
        };
        let target = (!explicit.is_null()).then_some(*explicit);
        if let Some(cached) = self.find_cached::<B>(env, target, register_natives.is_some())? {
            return Ok(cached);
        }
        let class = loader.load_class(env, B::CLASS_NAME, false)?.auto();
        self.publish_class(env, target, &class, register_natives)
    }

    fn find_cached<B: JavaBinding>(
        &self,
        env: &mut Env<'_>,
        target_loader: Option<&JClassLoader<'_>>,
        needs_natives: bool,
    ) -> Result<Option<Arc<B>>> {
        let buckets = self.buckets.lock().unwrap();
        let Some(bucket_idx) = find_bucket(env, &buckets, target_loader)? else {
            return Ok(None);
        };
        for entry in &buckets[bucket_idx].entries {
            if entry.type_id == TypeId::of::<B>()
                && (!needs_natives || entry.natives_registered)
                && entry
                    .class
                    .upgrade_local(env)?
                    .map(IntoAuto::auto)
                    .is_some()
            {
                return Ok(entry.binding.clone().downcast::<B>().ok());
            }
        }
        Ok(None)
    }

    fn registration(&self, env: &mut Env, class: &JClass) -> Result<Arc<Registration>> {
        let mut registrations = self.registrations.lock().unwrap();
        prune_registrations(env, &mut registrations)?;
        for registration in registrations.iter() {
            if let Some(existing) = registration.class.upgrade_local(env)?.map(IntoAuto::auto)
                && env.is_same_object(&*existing, class)?
            {
                return Ok(registration.clone());
            }
        }
        let registration = Arc::new(Registration {
            class: env.new_weak_ref(class)?,
            state: Mutex::new(RegistrationState::Pending),
            finished: Condvar::new(),
        });
        registrations.push(registration.clone());
        Ok(registration)
    }

    fn publish_class<B: JavaBinding>(
        &self,
        env: &mut Env<'_>,
        bucket_loader: Option<&JClassLoader<'_>>,
        class: &JClass<'_>,
        register_natives: Option<impl FnOnce(&mut Env<'_>, &JClass<'_>) -> Result<()>>,
    ) -> Result<Arc<B>> {
        let natives_registered = register_natives.is_some();
        if let Some(register) = register_natives {
            self.registration(env, class)?
                .run(|| register(env, class))?;
        }

        let binding = Arc::new(B::from_class(env, class)?);
        let weak_class = env.new_weak_ref(class)?;

        let mut buckets = self.buckets.lock().unwrap();
        prune_buckets(env, &mut buckets)?;
        let bucket_idx = match find_bucket(env, &buckets, bucket_loader)? {
            Some(idx) => idx,
            None => {
                let key = match bucket_loader {
                    Some(loader) => BucketKey::Loader(env.new_weak_ref(loader)?),
                    None => BucketKey::Bootstrap,
                };
                buckets.push(LoaderBucket {
                    key,
                    entries: Vec::new(),
                });
                buckets.len() - 1
            }
        };
        let bucket = &mut buckets[bucket_idx];
        for entry in &mut bucket.entries {
            if entry.type_id != TypeId::of::<B>() {
                continue;
            }
            if let Some(existing) = entry.class.upgrade_local(env)?.map(IntoAuto::auto)
                && env.is_same_object(&*existing, class)?
            {
                entry.natives_registered |= natives_registered;
                if let Ok(existing_binding) = entry.binding.clone().downcast::<B>() {
                    return Ok(existing_binding);
                }
            }
        }
        // Remove any stale entries for the same Rust binding type in this bucket.
        bucket
            .entries
            .retain(|entry| entry.type_id != TypeId::of::<B>());
        bucket.entries.push(BindingEntry {
            type_id: TypeId::of::<B>(),
            binding: binding.clone(),
            class: weak_class,
            natives_registered,
        });
        Ok(binding)
    }
}

fn prune_buckets(env: &mut Env<'_>, buckets: &mut Vec<LoaderBucket>) -> Result<()> {
    let mut i = 0;
    while i < buckets.len() {
        let alive = match &buckets[i].key {
            BucketKey::Bootstrap => true,
            BucketKey::Loader(weak) => weak.upgrade_local(env)?.map(IntoAuto::auto).is_some(),
        };
        if !alive {
            buckets.swap_remove(i);
            continue;
        }
        let mut j = 0;
        while j < buckets[i].entries.len() {
            let entry_alive = buckets[i].entries[j]
                .class
                .upgrade_local(env)?
                .map(IntoAuto::auto)
                .is_some();
            if entry_alive {
                j += 1;
            } else {
                buckets[i].entries.swap_remove(j);
            }
        }
        i += 1;
    }
    Ok(())
}

fn find_bucket(
    env: &mut Env<'_>,
    buckets: &[LoaderBucket],
    target_loader: Option<&JClassLoader<'_>>,
) -> Result<Option<usize>> {
    for (idx, bucket) in buckets.iter().enumerate() {
        match (&bucket.key, target_loader) {
            (BucketKey::Bootstrap, None) => return Ok(Some(idx)),
            (BucketKey::Loader(weak), Some(target)) => {
                if let Some(existing) = weak.upgrade_local(env)?.map(IntoAuto::auto)
                    && env.is_same_object(&*existing, target)?
                {
                    return Ok(Some(idx));
                }
            }
            _ => {}
        }
    }
    Ok(None)
}

fn prune_registrations(env: &mut Env, registrations: &mut Vec<Arc<Registration>>) -> Result<()> {
    let mut i = 0;
    while i < registrations.len() {
        if registrations[i]
            .class
            .upgrade_local(env)?
            .map(IntoAuto::auto)
            .is_some()
        {
            i += 1;
        } else {
            registrations.swap_remove(i);
        }
    }
    Ok(())
}
