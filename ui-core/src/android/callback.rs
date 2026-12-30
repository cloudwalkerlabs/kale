//! `io.cloudwalkerlabs.kale.NativeCallback`: a Java listener that forwards to a Rust
//! closure. The closure is freed by `release()`, which the owning component
//! calls on cleanup.

use super::bindings::NativeCallback;
use super::java::{self, JavaObject};
use jni::Env;
use jni::EnvUnowned;
use jni::objects::JClass;
use jni::refs::IntoAuto;
use jni::sys::jlong;
use std::ffi::c_void;
use std::rc::Rc;
use std::sync::Arc;

type Callback = Rc<dyn Fn()>;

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
