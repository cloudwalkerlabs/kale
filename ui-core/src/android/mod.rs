//! Android backend built on the classic `android.view.View` system.
//!
//! Rust owns real `View` objects through JNI. The only Java support code lives
//! in `android-lib`: `KaleActivity` (lifecycle), `KaleLayout`
//! (a `ViewGroup` whose measure/layout run in Rust, e.g. Flex) and `NativeCallback`
//! (listener trampolines).

pub mod activity_result;
mod app;
mod bindings;
mod callback;
mod inter_app;
mod java;
mod notifications;
mod permissions;
pub use permissions::should_show_permission_rationale;
pub mod ui;

pub use activity_result::{
    ActivityResult, ActivityResultLauncher, IntentSpec, IntoAndroidIntent, RESULT_CANCELED,
    RESULT_FIRST_USER, RESULT_OK, finish_with_result, launch_intent, use_activity_result,
};
pub use app::{
    MountedView, mount_view, on_load, on_load_with_state, register_back_handler,
    register_scoped_back_handler,
};
pub use callback::register_scoped_click_listener;
pub use java::JavaObject;
pub use ui::*;

#[doc(hidden)]
pub use jni as __jni;

/// Declares the app's entry point. Expands to `JNI_OnLoad`, which registers
/// the backend's native methods and remembers `setup` for every
/// `KaleActivity` that starts.
///
/// ```ignore
/// fn app(ctx: &mut SetupContext) { /* build components */ }
/// kale_ui_core::android_main!(app);
/// ```
#[macro_export]
macro_rules! android_main {
    ($setup:expr) => {
        #[unsafe(no_mangle)]
        pub unsafe extern "system" fn JNI_OnLoad(
            vm: *mut $crate::android::__jni::sys::JavaVM,
            _reserved: *mut ::std::ffi::c_void,
        ) -> $crate::android::__jni::sys::jint {
            unsafe { $crate::android::on_load(vm, $setup) }
        }
    };
}
