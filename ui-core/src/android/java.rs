//! Thin helpers over the `jni` crate.

use jni::errors::{Error, JniError, Result};
use jni::objects::{JClass, JObject, JString};
use jni::refs::{Global, IntoAuto, Reference};
use jni::signature::RuntimeMethodSignature;
use jni::strings::JNIString;
use jni::{Env, JValue, JValueOwned, JavaVM};
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

type AppClass = Arc<Global<JClass<'static>>>;

static APP_CLASSES: LazyLock<Mutex<HashMap<&'static str, AppClass>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

pub(crate) fn keep_app_class(env: &Env, name: &'static str, class: &JClass) {
    let class = check(env, env.new_global_ref(class), name);
    APP_CLASSES.lock().unwrap().insert(name, Arc::new(class));
}

pub(crate) fn app_class(name: &str) -> Option<AppClass> {
    APP_CLASSES.lock().unwrap().get(name).cloned()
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
    match app_class(class) {
        Some(class) => env.call_static_method(&**class, name, sig.method_signature(), args),
        None => env.call_static_method(JNIString::new(class), name, sig.method_signature(), args),
    }
}

pub(crate) fn call_static_void(class: &str, name: &str, sig: &str, args: &[JValue]) {
    with_env(|env| {
        let result = static_method(env, class, name, sig, args);
        check(env, result, name);
    });
}

pub(crate) fn call_static_object(
    class: &str,
    name: &str,
    sig: &str,
    args: &[JValue],
) -> Option<JavaObject> {
    with_env(|env| {
        let result = static_method(env, class, name, sig, args);
        let object = check(env, result, name).l().expect("object return");
        JavaObject::from_local(env, object)
    })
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

    fn from_local(env: &Env, object: JObject) -> Option<Self> {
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
            // Looper callbacks can run outside a Java native-method frame.
            let obj = match app_class(class) {
                Some(class) => env.new_object(&**class, sig.method_signature(), args),
                None => env.new_object(JNIString::new(class), sig.method_signature(), args),
            };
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

    pub fn set_long_field(&self, name: &str, value: i64) {
        with_env(|env| {
            let result = env.set_field(
                self.as_obj(),
                JNIString::new(name),
                jni::jni_sig!("J"),
                JValue::Long(value),
            );
            check(env, result, name);
        });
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
