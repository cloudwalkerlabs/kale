//! Typed Java access with a weak class reference and cached member IDs.
//!
//! Declare the members you use, then load a binding once per host. The binding
//! can be shared between threads. Each operation takes the calling thread's
//! [`jni::Env`]. A collected class yields [`jni::errors::Error::ObjectFreed`]
//! and the host can load a fresh binding.
//!
//! ```no_run
//! use kale_jni::{declare_java_access, jni};
//! use jni::{Env, errors::Result, objects::JObject, refs::LoaderContext};
//!
//! declare_java_access! {
//!     class my.example.ClassName {
//!         public static void funcA(String a, int b);
//!         public String funcC(my.example.OtherClass c);
//!         public double my_field;
//!     }
//! }
//!
//! fn load(env: &mut Env, loader: &LoaderContext) -> Result<ClassName> {
//!     ClassName::load(env, loader)
//! }
//!
//! fn update(env: &mut Env, binding: &ClassName, object: &JObject, other: &JObject) -> Result<()> {
//!     let receiver = binding.bind(env, object)?;
//!     let name = env.new_string("hello")?;
//!     binding.funcA(env, &name, 42)?;
//!     receiver.set_my_field(env, 1.5)?;
//!     let _result = receiver.funcC(env, other)?;
//!     Ok(())
//! }
//! ```
//!
//! Keep the binding returned by `load` for repeated updates. Java names are
//! preserved. Use `as rust_name` after a method's parameter
//! list to distinguish overloads. Fields generate `get_name` and `set_name`
//! methods. A `final` field only generates a getter. Use `String` or
//! `java.lang.String` for Java strings and fully qualified names for other
//! object types. Pass null with `JObject::null()` or `JString::null()`.
//! Object results are optional local references in the current JNI frame.
//! For a host with its own loader, pass `LoaderContext::Loader` explicitly.
//! `FromObject` tries the thread context loader first.
//!
//! Binding a receiver checks its type once. Each call promotes the weak class
//! reference for the duration of dispatch. The first successful lookup caches
//! the ID on that binding. There is no process-wide class or member cache.
//! JNI errors, including pending Java exceptions, are returned to the caller.

pub use jni;
pub use kale_jni_macros::declare_java_access;

#[doc(hidden)]
pub mod __private {
    use jni::{
        Env,
        errors::{Error, Result},
        objects::{JClass, JObject, JString},
        refs::{Auto, IntoAuto, LoaderContext, Weak},
        strings::JNIStr,
    };
    use std::sync::OnceLock;

    /// A binding never switches classes. Its IDs are usable only while a
    /// promoted local reference to this class is alive.
    pub struct Class(Weak<JClass<'static>>);

    impl Class {
        pub fn load(env: &mut Env, loader: &LoaderContext, name: &'static JNIStr) -> Result<Self> {
            let class = loader.load_class(env, name, false)?.auto();
            Ok(Self(env.new_weak_ref(&*class)?))
        }

        pub fn promote<'local>(
            &self,
            env: &mut Env<'local>,
        ) -> Result<Auto<'local, JClass<'local>>> {
            self.0
                .upgrade_local(env)?
                .map(IntoAuto::auto)
                .ok_or(Error::ObjectFreed)
        }

        pub fn check_receiver(&self, env: &mut Env, object: &JObject) -> Result<()> {
            if object.is_null() {
                return Err(Error::NullPtr("Java receiver"));
            }
            let class = self.promote(env)?;
            if !env.is_instance_of(object, &*class)? {
                return Err(Error::WrongObjectType);
            }
            Ok(())
        }
    }

    /// The macro emits one immutable descriptor per declaration.
    pub struct Descriptor<S> {
        pub name: &'static JNIStr,
        pub signature: S,
    }

    /// A slot belongs to exactly one class binding. Only declared object
    /// parameters need additional weak class references.
    pub struct Member<I, const N: usize> {
        id: OnceLock<I>,
        parameters: [OnceLock<Class>; N],
    }

    impl<I, const N: usize> Default for Member<I, N> {
        fn default() -> Self {
            Self {
                id: OnceLock::new(),
                parameters: std::array::from_fn(|_| OnceLock::new()),
            }
        }
    }

    impl<I: Copy, const N: usize> Member<I, N> {
        pub fn id(&self, lookup: impl FnOnce() -> Result<I>) -> Result<I> {
            resolve(&self.id, lookup).copied()
        }

        pub fn check_argument(
            &self,
            env: &mut Env,
            class: &JClass,
            index: usize,
            object: &JObject,
            name: &'static JNIStr,
        ) -> Result<()> {
            if object.is_null() {
                return Ok(());
            }
            let parameter = resolve(&self.parameters[index], || {
                // Resolve in the declaring class's namespace, including the
                // bootstrap loader when getClassLoader returns null.
                let loader = class.get_class_loader(env)?.auto();
                let name = JString::from_jni_str(env, name)?.auto();
                let expected = JClass::for_name_with_loader(env, &*name, false, &*loader)?.auto();
                Ok(Class(env.new_weak_ref(&*expected)?))
            })?;
            let expected = parameter.promote(env)?;
            if !env.is_instance_of(object, &*expected)? {
                return Err(Error::WrongObjectType);
            }
            Ok(())
        }
    }

    /// JNI lookup can run a class initializer that calls back into Rust.
    /// Do it outside the lock. A racing first call may resolve the same ID.
    fn resolve<T>(slot: &OnceLock<T>, lookup: impl FnOnce() -> Result<T>) -> Result<&T> {
        if let Some(value) = slot.get() {
            return Ok(value);
        }
        let value = lookup()?;
        Ok(slot.get_or_init(|| value))
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn failed_lookup_can_retry_and_reenter() {
            let slot = OnceLock::new();
            assert!(resolve(&slot, || Err(Error::ObjectFreed)).is_err());
            let id = resolve(&slot, || {
                resolve(&slot, || Ok(7))?;
                Ok(7)
            })
            .unwrap();
            assert_eq!(*id, 7);
            assert_eq!(*resolve(&slot, || unreachable!()).unwrap(), 7);
        }
    }
}
