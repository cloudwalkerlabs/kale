//! Thin helpers over `jni` and `kale-jni`.
//!
//! App and AndroidX classes are resolved through a loader-scoped weak
//! [`LoaderRegistry`] rather than a process-wide strong `Global<JClass>` table.
//! Only weak references to `ClassLoader`s and `JClass`es are retained so
//! host-owned classes remain collectible once live host objects are dropped.

use jni::errors::{Error, JniError, Result};
use jni::objects::{JClass, JClassLoader, JObject, JString};
use jni::refs::{Auto, Global, IntoAuto, LoaderContext, Reference, Weak};
use jni::signature::RuntimeMethodSignature;
use jni::strings::JNIString;
use jni::{Env, JValue, JValueOwned, JavaVM, NativeMethod};
use kale_jni::{JavaBinding, LoaderRegistry};
use std::cell::RefCell;
use std::ffi::c_void;
use std::sync::{Arc, Mutex};

/// Process-wide loader-scoped weak cache of typed `kale-jni` bindings.
static REGISTRY: LoaderRegistry = LoaderRegistry::new();

/// Weak reference to the most recent app `ClassLoader` observed from
/// `JNI_OnLoad` or a live host activity. Never pins the loader strongly.
static DEFAULT_LOADER: Mutex<Option<Weak<JClassLoader<'static>>>> = Mutex::new(None);

thread_local! {
    /// Stack of active host `ClassLoader` weak refs installed for the current
    /// callback (for example an `ALooper` tick or a host mount).
    static LOADER_STACK: RefCell<Vec<Weak<JClassLoader<'static>>>> = const { RefCell::new(Vec::new()) };
}

/// Records `loader` weakly as the fallback loader when no scoped loader is
/// active on the current thread.
pub(crate) fn set_default_loader(env: &Env, loader: &JClassLoader) {
    if loader.is_null() {
        return;
    }
    let weak = check(env, env.new_weak_ref(loader), "new_weak_ref(ClassLoader)");
    *DEFAULT_LOADER.lock().unwrap() = Some(weak);
}

/// Captures a weak reference to `object`'s class loader, if non-null, and
/// refreshes the weak default loader.
pub(crate) fn capture_object_loader(
    env: &mut Env,
    object: &JObject,
) -> Option<Weak<JClassLoader<'static>>> {
    if object.is_null() {
        return None;
    }
    let class = checked(env, "get_object_class", |env| env.get_object_class(object)).auto();
    let loader = checked(env, "get_class_loader", |env| class.get_class_loader(env)).auto();
    if loader.is_null() {
        return None;
    }
    set_default_loader(env, &loader);
    let weak = env.new_weak_ref(&*loader);
    Some(check(env, weak, "new_weak_ref(ClassLoader)"))
}

/// Restores the thread-local active loader stack when dropped.
pub(crate) struct LoaderScopeGuard {
    pushed: bool,
}

impl Drop for LoaderScopeGuard {
    fn drop(&mut self) {
        if self.pushed {
            LOADER_STACK.with(|stack| {
                stack.borrow_mut().pop();
            });
        }
    }
}

/// Installs `loader` as the active class loader for the current thread until
/// the returned guard is dropped.
///
/// The caller must keep the loader or one of its classes live for the guard's
/// lifetime.
pub(crate) fn push_loader(env: &Env, loader: Option<&JClassLoader>) -> LoaderScopeGuard {
    let Some(loader) = loader.filter(|loader| !loader.is_null()) else {
        return LoaderScopeGuard { pushed: false };
    };
    let weak = check(env, env.new_weak_ref(loader), "push_loader");
    LOADER_STACK.with(|stack| stack.borrow_mut().push(weak));
    LoaderScopeGuard { pushed: true }
}

/// Java can deliver a callback outside a tick, after another host has become
/// the default. The incoming class stays live for the duration of the call.
pub(crate) fn callback_loader(class: &JClass) -> LoaderScopeGuard {
    with_env(|env| {
        let loader = checked(env, "callback class loader", |env| {
            class.get_class_loader(env)
        })
        .auto();
        push_loader(env, Some(&loader))
    })
}

/// Promotes the active loader for the current thread (falling back to the weak
/// default loader) into a local reference for the current JNI frame.
fn active_loader<'local>(env: &mut Env<'local>) -> Option<Auto<'local, JClassLoader<'local>>> {
    let scoped = LOADER_STACK.with(|stack| {
        let stack = stack.borrow();
        stack.iter().rev().find_map(|weak| {
            checked(env, "scoped loader", |env| weak.upgrade_local(env)).map(IntoAuto::auto)
        })
    });
    if scoped.is_some() {
        return scoped;
    }
    let mut default = DEFAULT_LOADER.lock().unwrap();
    let weak = default.as_ref()?;
    match checked(env, "default loader", |env| weak.upgrade_local(env)) {
        Some(loader) => Some(loader.auto()),
        None => {
            *default = None;
            None
        }
    }
}

/// Runs `f` with the active `LoaderContext` (the scoped or default app
/// `ClassLoader`, or `LoaderContext::None` if none is active).
pub(crate) fn with_app_loader<'local, T>(
    env: &mut Env<'local>,
    f: impl FnOnce(&mut Env<'local>, &LoaderContext<'_, '_>) -> T,
) -> T {
    let loader = active_loader(env);
    let context = match loader.as_deref() {
        Some(loader) => LoaderContext::Loader(loader),
        None => LoaderContext::None,
    };
    f(env, &context)
}

/// Resolves and weakly caches a bootstrap/Android SDK binding `B`.
pub(crate) fn system_binding<B: JavaBinding>(env: &mut Env) -> Result<Arc<B>> {
    // An explicit null loader selects the bootstrap loader even when a host
    // changes the calling thread's context loader.
    REGISTRY.get::<B>(env, &LoaderContext::Loader(&JClassLoader::null()))
}

/// Use the receiver's defining loader for an object that can outlive its host
/// or be used on a worker thread, such as a picked document.
pub(crate) fn object_binding<B: JavaBinding>(env: &mut Env, object: &JavaObject) -> Result<Arc<B>> {
    let class = env.get_object_class(object.as_obj())?.auto();
    let loader = class.get_class_loader(env)?.auto();
    REGISTRY.get::<B>(env, &LoaderContext::Loader(&loader))
}

/// Resolves and weakly caches an app or AndroidX binding `B` in the active
/// host class loader.
pub(crate) fn app_binding<B: JavaBinding>(env: &mut Env) -> Result<Arc<B>> {
    with_app_loader(env, |env, loader| REGISTRY.get::<B>(env, loader))
}

/// Resolves and weakly caches an app binding `B`, ensuring its native methods
/// are registered for each distinct loaded class identity before use.
pub(crate) fn app_binding_with_natives<B: JavaBinding>(
    env: &mut Env,
    methods: &[(&str, &str, *mut c_void)],
) -> Result<Arc<B>> {
    with_app_loader(env, |env, loader| {
        REGISTRY.get_with_natives::<B>(env, loader, |env, class| {
            register_native_methods(env, class, methods)
        })
    })
}

/// Resolves an optional app binding `B`, clearing any Java exception and
/// returning `None` if the class is not present in the app's Android AAR.
pub(crate) fn try_app_binding<B: JavaBinding>(env: &mut Env) -> Option<Arc<B>> {
    match app_binding::<B>(env) {
        Ok(binding) => Some(binding),
        Err(_) => {
            env.exception_clear();
            None
        }
    }
}

/// Resolves an optional app binding `B` and registers its native methods if the
/// class is present in the app's Android AAR.
pub(crate) fn try_app_binding_with_natives<B: JavaBinding>(
    env: &mut Env,
    methods: &[(&str, &str, *mut c_void)],
) -> Option<Arc<B>> {
    match app_binding_with_natives::<B>(env, methods) {
        Ok(binding) => Some(binding),
        Err(_) => {
            env.exception_clear();
            None
        }
    }
}

/// Registers an already resolved `JClass` and its native methods in the weak
/// loader registry (used during `JNI_OnLoad`).
pub(crate) fn register_loaded_class<B: JavaBinding>(
    env: &mut Env,
    class: &JClass,
    methods: &[(&str, &str, *mut c_void)],
) -> Result<Arc<B>> {
    let register = (!methods.is_empty()).then_some(|env: &mut Env<'_>, class: &JClass<'_>| {
        register_native_methods(env, class, methods)
    });
    REGISTRY.register_class::<B>(env, class, register)
}

pub(crate) fn register_native_methods(
    env: &mut Env,
    class: &JClass,
    methods: &[(&str, &str, *mut c_void)],
) -> Result<()> {
    if methods.is_empty() {
        return Ok(());
    }
    let descriptors: Vec<_> = methods
        .iter()
        .map(|&(name, sig, function)| (JNIString::new(name), JNIString::new(sig), function))
        .collect();
    // Each call site supplies the descriptor and its matching JNI callback.
    let native_methods: Vec<_> = descriptors
        .iter()
        .map(|(name, sig, function)| unsafe { NativeMethod::from_raw_parts(name, sig, *function) })
        .collect();
    unsafe { env.register_native_methods(class, &native_methods) }
}

pub(crate) fn static_method<'local>(
    env: &mut Env<'local>,
    class: &str,
    name: &str,
    sig: &str,
    args: &[JValue],
) -> Result<JValueOwned<'local>> {
    let name = JNIString::new(name);
    let sig = RuntimeMethodSignature::from_str(sig)?;
    let binary = JNIString::new(class.replace('/', "."));
    let class = with_app_loader(env, |env, loader| loader.load_class(env, &binary, false))?.auto();
    env.call_static_method(&*class, name, sig.method_signature(), args)
}

/// Borrows the current JNI frame, attaching the thread if needed.
pub(crate) fn with_env<T>(f: impl FnOnce(&mut Env) -> T) -> T {
    let vm = JavaVM::singleton().expect("JavaVM not initialised");
    let mut f = Some(f);
    let result = vm.with_top_local_frame(|env| Ok(f.take().unwrap()(env)));
    match result {
        Err(Error::JniCall(JniError::ThreadDetached)) => {
            vm.attach_current_thread(|env| Ok(f.unwrap()(env)))
        }
        result => result,
    }
    .expect("get current thread JNI environment")
}

/// Runs `f` with the current JNI frame and unwraps its result, printing and
/// clearing any pending Java exception on failure.
pub(crate) fn with_env_checked<T>(what: &str, f: impl FnOnce(&mut Env) -> Result<T>) -> T {
    with_env(|env| checked(env, what, f))
}

/// Runs `f` with `env` and unwraps its result, printing and clearing any
/// pending Java exception on failure.
pub(crate) fn checked<'local, T>(
    env: &mut Env<'local>,
    what: &str,
    f: impl FnOnce(&mut Env<'local>) -> Result<T>,
) -> T {
    let result = f(env);
    check(env, result, what)
}

/// Unwraps a JNI result. A pending Java exception is printed to logcat and
/// cleared before panicking, so it never leaks into unrelated JNI calls.
pub(crate) fn check<T>(env: &Env, result: Result<T>, what: &str) -> T {
    clear_exception(env, result).unwrap_or_else(|err| panic!("JNI call failed ({what}): {err}"))
}

pub(crate) fn clear_exception<T>(env: &Env, result: Result<T>) -> Result<T> {
    if matches!(result, Err(Error::JavaException)) {
        let _ = env.exception_describe();
        let _ = env.exception_clear();
    }
    result
}

/// A global reference to a Java object.
///
/// Equality is reference identity of the underlying global: clones of the
/// same `JavaObject` compare equal, two separately created global refs to the
/// same Java object do not.
#[derive(Clone, Debug)]
pub struct JavaObject(Arc<Global<JObject<'static>>>);

impl PartialEq for JavaObject {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for JavaObject {}

impl JavaObject {
    pub fn new(env: &Env, obj: &JObject) -> Self {
        Self(Arc::new(check(
            env,
            env.new_global_ref(obj),
            "new_global_ref",
        )))
    }

    pub(crate) fn from_local(env: &Env, object: JObject) -> Option<Self> {
        if object.is_null() {
            return None;
        }
        let object = object.auto();
        Some(Self::new(env, &object))
    }

    /// Instantiates `class` with the given constructor.
    pub fn construct(class: &str, sig: &str, args: &[JValue]) -> Self {
        with_env(|env| {
            let sig = check(env, RuntimeMethodSignature::from_str(sig), class);
            let binary = JNIString::new(class.replace('/', "."));
            let resolved =
                with_app_loader(env, |env, loader| loader.load_class(env, &binary, false));
            let resolved = check(env, resolved, class).auto();
            let obj = env.new_object(&*resolved, sig.method_signature(), args);
            let obj = check(env, obj, class).auto();
            Self::new(env, &obj)
        })
    }

    pub fn as_obj(&self) -> &JObject<'static> {
        &self.0
    }

    /// Calls a Java method and returns its value in the supplied JNI frame.
    /// Use `call_object` to keep an object result past the frame.
    pub fn call<'local>(
        &self,
        env: &mut Env<'local>,
        name: &str,
        sig: &str,
        args: &[JValue],
    ) -> JValueOwned<'local> {
        self.try_call(env, name, sig, args)
            .unwrap_or_else(|err| panic!("JNI call failed ({name}): {err}"))
    }

    /// Calls a method in the supplied JNI frame. Java exceptions are logged
    /// and cleared before returning the error.
    pub fn try_call<'local>(
        &self,
        env: &mut Env<'local>,
        name: &str,
        sig: &str,
        args: &[JValue],
    ) -> Result<JValueOwned<'local>> {
        let result = env.call_method(
            self.as_obj(),
            JNIString::new(name),
            RuntimeMethodSignature::from_str(sig)?.method_signature(),
            args,
        );
        clear_exception(env, result)
    }

    pub fn call_void(&self, name: &str, sig: &str, args: &[JValue]) {
        with_env(|env| {
            self.call(env, name, sig, args);
        });
    }

    pub fn call_bool(&self, name: &str) -> bool {
        with_env(|env| {
            self.call(env, name, "()Z", &[])
                .z()
                .expect("boolean return")
        })
    }

    pub fn call_int(&self, name: &str) -> i32 {
        self.call_int_with_args(name, "()I", &[])
    }

    pub(crate) fn call_int_with_args(&self, name: &str, sig: &str, args: &[JValue]) -> i32 {
        with_env(|env| self.call(env, name, sig, args).i().expect("int return"))
    }

    /// Calls a method returning an object and wraps it in a global ref.
    pub fn call_object(&self, name: &str, sig: &str, args: &[JValue]) -> Option<JavaObject> {
        with_env(|env| {
            let obj = self.call(env, name, sig, args).l().expect("object return");
            Self::from_local(env, obj)
        })
    }

    /// Calls a method returning a nullable String.
    pub fn try_call_string(&self, name: &str) -> Result<Option<String>> {
        with_env(|env| {
            let object = self.try_call(env, name, "()Ljava/lang/String;", &[])?.l()?;
            if object.is_null() {
                return Ok(None);
            }
            let object = object.auto();
            let result = env
                .as_cast::<JString>(&*object)
                .and_then(|value| value.try_to_string(env));
            clear_exception(env, result).map(Some)
        })
    }

    pub fn is_same(&self, other: &JObject) -> bool {
        with_env(|env| {
            check(
                env,
                env.is_same_object(self.as_obj(), other),
                "is_same_object",
            )
        })
    }

    /// Calls a `(CharSequence)V` setter such as `TextView.setText`.
    pub fn set_text(&self, method: &str, text: &str) {
        with_env(|env| {
            let result = env.new_string(text);
            let string = check(env, result, "new_string").auto();
            self.call(
                env,
                method,
                "(Ljava/lang/CharSequence;)V",
                &[JValue::Object(&*string)],
            );
        });
    }

    pub fn get_float_field(&self, name: &str) -> f32 {
        with_env(|env| {
            let result = env
                .get_field(self.as_obj(), JNIString::new(name), jni::jni_sig!("F"))
                .and_then(|v| v.f());
            check(env, result, name)
        })
    }
}
