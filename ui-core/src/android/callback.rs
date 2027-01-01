//! `io.cloudwalkerlabs.kale.NativeCallback`: a Java listener that forwards to a Rust
//! closure. The closure is freed by `release()`, which the owning component
//! calls on cleanup.

use super::bindings::NativeCallback;
use super::java::{self, JavaObject};
use jni::Env;
use jni::EnvUnowned;
use jni::objects::{JClass, JValue};
use jni::refs::IntoAuto;
use jni::sys::jlong;
use kale_core::SetupContext;
use std::ffi::c_void;
use std::rc::Rc;
use std::sync::Arc;

type Callback = Rc<dyn Fn()>;

/// Installs a component-owned Android `View.OnClickListener` on the UI thread.
///
/// Pass the name of a setter accepting a single `View.OnClickListener`, such as
/// `setOnClickListener` or `setNavigationOnClickListener` on a toolbar.
/// Android replaces the previous listener in that slot. Each component releases
/// its own closure on cleanup. A retained listener then ignores clicks, and
/// cleanup never clears a subsequent registration or restores an older one.
///
/// # Panics
///
/// Panics if the setter is missing, has a different signature, or throws.
pub fn register_scoped_click_listener(
    ctx: &SetupContext,
    target: &JavaObject,
    setter: &str,
    on_click: impl Fn() + 'static,
) {
    struct CallbackGuard(Option<JavaObject>);

    impl Drop for CallbackGuard {
        fn drop(&mut self) {
            if let Some(listener) = self.0.take() {
                release_callback(&listener);
            }
        }
    }

    let mut guard = CallbackGuard(Some(new_callback(on_click)));
    target.call_void(
        setter,
        "(Landroid/view/View$OnClickListener;)V",
        &[JValue::Object(guard.0.as_ref().unwrap().as_obj())],
    );
    let listener = guard.0.take().unwrap();
    ctx.on_cleanup(move || release_callback(&listener));
}

const NATIVES: &[(&str, &str, *mut c_void)] = &[
    ("nativeInvoke", "(J)V", native_invoke as *mut c_void),
    ("nativeRelease", "(J)V", native_release as *mut c_void),
];

pub(crate) fn binding(env: &mut Env) -> Arc<NativeCallback> {
    java::checked(env, "NativeCallback", |env| {
        java::app_binding_with_natives::<NativeCallback>(env, NATIVES)
    })
}

/// Creates a `NativeCallback` running `f` on the main thread.
pub(crate) fn new_callback(f: impl Fn() + 'static) -> JavaObject {
    let handle = Box::into_raw(Box::new(Rc::new(f) as Callback));
    java::with_env_checked("NativeCallback.<init>", |env| {
        let binding = java::app_binding_with_natives::<NativeCallback>(env, NATIVES)?;
        let obj = binding.new(env, handle as jlong)?.auto();
        Ok(JavaObject::new(env, &obj))
    })
}

/// Releases a `NativeCallback`, freeing its Rust closure.
pub(crate) fn release_callback(callback: &JavaObject) {
    java::with_env_checked("NativeCallback.release", |env| {
        let binding = java::app_binding_with_natives::<NativeCallback>(env, NATIVES)?;
        binding.bind(env, callback.as_obj())?.release(env)
    });
}

pub(crate) fn register_natives(env: &mut Env) {
    let _ = binding(env);
}

extern "system" fn native_invoke(_env: EnvUnowned, class: JClass, handle: jlong) {
    let _guard = java::callback_loader(&class);
    // Clone the Rc so the closure stays alive even if it calls `release()`
    // on its own NativeCallback during execution.
    let callback = unsafe { (&*(handle as *const Callback)).clone() };
    callback();
}

extern "system" fn native_release(_env: EnvUnowned, class: JClass, handle: jlong) {
    let _guard = java::callback_loader(&class);
    drop(unsafe { Box::from_raw(handle as *mut Callback) });
}
