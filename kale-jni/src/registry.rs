use jni::{
    Env,
    errors::Result,
    objects::{JClass, JClassLoader},
    refs::{Auto, IntoAuto, LoaderContext, Reference, Weak},
    strings::JNIStr,
};
use std::{
    any::{Any, TypeId},
    sync::{Arc, Mutex},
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

/// Loader-scoped cache of weak [`JavaBinding`]s.
///
/// The registry holds only weak references to class loaders and loaded classes,
/// so neither prevents garbage collection once the host drops its references.
/// Native methods registered through [`Self::get_with_natives`] are installed
/// once for each distinct loaded class identity before the binding is used.
pub struct LoaderRegistry {
    buckets: Mutex<Vec<LoaderBucket>>,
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
        let mut buckets = self.buckets.lock().unwrap();
        prune_buckets(env, &mut buckets)
    }

    fn get_inner<B: JavaBinding>(
        &self,
        env: &mut Env<'_>,
        loader: &LoaderContext<'_, '_>,
        register_natives: Option<impl FnOnce(&mut Env<'_>, &JClass<'_>) -> Result<()>>,
    ) -> Result<Arc<B>> {
        let owned_loader = match loader {
            LoaderContext::FromObject(object) if !object.is_null() => {
                let class = env.get_object_class(object)?.auto();
                let class_loader = class.get_class_loader(env)?.auto();
                (!class_loader.is_null()).then_some(class_loader)
            }
            _ => None,
        };
        let target_loader: Option<&JClassLoader<'_>> = match loader {
            LoaderContext::Loader(class_loader) if !class_loader.is_null() => Some(*class_loader),
            LoaderContext::FromObject(_) => owned_loader.as_deref(),
            _ => None,
        };
        let needs_natives = register_natives.is_some();

        // Fast path: check for a live cached binding under this loader without
        // invoking any Java code while holding the mutex.
        if let Some(cached) = self.find_cached::<B>(env, target_loader, needs_natives)? {
            return Ok(cached);
        }

        // Slow path: load the class outside the lock so Java class loading or
        // initialization can safely reenter Rust.
        let class = loader.load_class(env, B::CLASS_NAME, false)?.auto();
        let resolved_loader = if target_loader.is_none() {
            let class_loader = class.get_class_loader(env)?.auto();
            (!class_loader.is_null()).then_some(class_loader)
        } else {
            None
        };
        let bucket_loader = target_loader.or(resolved_loader.as_deref());
        self.publish_class(env, bucket_loader, &class, register_natives)
    }

    fn find_cached<B: JavaBinding>(
        &self,
        env: &mut Env<'_>,
        target_loader: Option<&JClassLoader<'_>>,
        needs_natives: bool,
    ) -> Result<Option<Arc<B>>> {
        let mut buckets = self.buckets.lock().unwrap();
        prune_buckets(env, &mut buckets)?;
        let Some(bucket_idx) = find_bucket(env, &buckets, target_loader)? else {
            return Ok(None);
        };
        let bucket = &mut buckets[bucket_idx];
        let mut found = None;
        let mut dead_indices = Vec::new();
        for (idx, entry) in bucket.entries.iter().enumerate() {
            if entry.type_id != TypeId::of::<B>() {
                continue;
            }
            let alive = entry
                .class
                .upgrade_local(env)?
                .map(IntoAuto::auto)
                .is_some();
            if !alive {
                dead_indices.push(idx);
                continue;
            }
            if !needs_natives || entry.natives_registered {
                found = entry.binding.clone().downcast::<B>().ok();
                break;
            }
        }
        for idx in dead_indices.into_iter().rev() {
            bucket.entries.swap_remove(idx);
        }
        Ok(found)
    }

    fn publish_class<B: JavaBinding>(
        &self,
        env: &mut Env<'_>,
        bucket_loader: Option<&JClassLoader<'_>>,
        class: &JClass<'_>,
        register_natives: Option<impl FnOnce(&mut Env<'_>, &JClass<'_>) -> Result<()>>,
    ) -> Result<Arc<B>> {
        let needs_natives = register_natives.is_some();

        // Check if this exact class identity already has natives registered
        // (for instance through a parent class loader or a concurrent load).
        let already_registered = if needs_natives {
            let mut buckets = self.buckets.lock().unwrap();
            prune_buckets(env, &mut buckets)?;
            has_registered_identity::<B>(env, &buckets, class)?
        } else {
            false
        };

        // Register native methods outside the lock before exposing the binding.
        let did_register = if let Some(register) = register_natives {
            if !already_registered {
                register(env, class)?;
            }
            true
        } else {
            false
        };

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
                if did_register {
                    entry.natives_registered = true;
                }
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
            natives_registered: did_register,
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

fn has_registered_identity<B: JavaBinding>(
    env: &mut Env<'_>,
    buckets: &[LoaderBucket],
    class: &JClass<'_>,
) -> Result<bool> {
    for bucket in buckets {
        for entry in &bucket.entries {
            if entry.type_id == TypeId::of::<B>()
                && entry.natives_registered
                && let Some(existing) = entry.class.upgrade_local(env)?.map(IntoAuto::auto)
                && env.is_same_object(&*existing, class)?
            {
                return Ok(true);
            }
        }
    }
    Ok(false)
}
