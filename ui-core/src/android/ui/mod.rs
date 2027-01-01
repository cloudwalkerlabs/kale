use super::java::JavaObject;
use crate::widgets::{NativeView, NativeViewRegistry};
use kale_core::{ContextKey, SetupContext, Signal};
use std::rc::Rc;

mod accessibility;
pub mod button;
pub mod canvas;
pub mod divider;
pub(crate) mod drawer;
pub(crate) mod file_picker;
pub mod flex;
pub mod image;
pub mod label;
pub mod layout;
pub mod list;
mod navigation_stack;
pub(crate) mod overlay;
pub mod picker;
pub mod platform;
pub mod pressable;
pub mod progress_indicator;
pub mod scroll_view;
pub mod secure_input;
pub mod slider;
pub mod stack;
mod surface;
pub(crate) mod tab_view;
pub mod text_input;
pub mod toggle;
pub mod window;
pub use window::{host_child, mount_pane, pane};

pub(crate) static VIEW_REGISTRY_KEY: ContextKey<Rc<dyn NativeViewRegistry<JavaObject>>> =
    ContextKey::new();

/// The hosting `android.app.Activity`, provided at the root of the tree.
pub static ACTIVITY: ContextKey<JavaObject> = ContextKey::new();

/// Wakes the activity's tick loop; provided at the root next to [`ACTIVITY`].
pub(crate) static TICK_WAKER: ContextKey<std::task::Waker> = ContextKey::new();

pub(crate) fn activity(ctx: &SetupContext) -> JavaObject {
    ctx.use_context(&ACTIVITY)
        .expect("component must be set up under a KaleActivity or mount_view")
        .read()
}

/// Creates a view whose only constructor argument is a `Context`.
pub(crate) fn new_view(ctx: &SetupContext, class: &str) -> JavaObject {
    JavaObject::construct(
        class,
        "(Landroid/content/Context;)V",
        &[jni::objects::JValue::Object(activity(ctx).as_obj())],
    )
}

/// Declares typed wrappers over [`JavaObject`] so each widget is a distinct
/// `NativeView` type, mirroring how other backends use the native view class.
macro_rules! java_view_types {
    ($($(#[$meta:meta])* $name:ident),* $(,)?) => {$(
        $(#[$meta])*
        #[derive(Clone, Debug, PartialEq, Eq)]
        pub struct $name(pub JavaObject);

        impl std::ops::Deref for $name {
            type Target = JavaObject;

            fn deref(&self) -> &JavaObject {
                &self.0
            }
        }

        impl From<$name> for JavaObject {
            fn from(view: $name) -> JavaObject {
                view.0
            }
        }
    )*};
}

java_view_types! {
    /// `android.widget.TextView`
    TextView,
    /// `io.cloudwalkerlabs.kale.KaleEditText` showing a [`text_input::TextInput`].
    EditTextView,
    /// `android.widget.ImageView`
    ImageView,
    /// `android.widget.Button`
    ButtonView,
    /// `io.cloudwalkerlabs.kale.KaleLayout` driven by [`flex::Flex`]
    FlexLayout,
    /// `android.widget.FrameLayout` hosting the activity content.
    ContentFrame,
    /// `androidx.recyclerview.widget.RecyclerView` showing a [`list::ListView`].
    RecyclerView,
    /// `android.widget.SeekBar` showing a [`slider::Slider`].
    SeekBarView,
    /// `android.widget.ProgressBar` showing a [`progress_indicator::ProgressIndicator`].
    ProgressBarView,
    /// `io.cloudwalkerlabs.kale.KaleLayout` driven by [`stack::Stack`]
    StackLayoutView,
    /// `io.cloudwalkerlabs.kale.KaleCanvasView` showing a [`canvas::Canvas`]
    CanvasView,
}

/// Creates an Android view once per mount on the UI thread. The factory can
/// install listeners and register their removal with [`SetupContext::on_cleanup`].
/// The resulting component keeps the concrete handle for `.bind(...)` and
/// registers the base view with the nearest Kale container.
///
/// Return a [`JavaObject`] holding a global reference to an `android.view.View`,
/// or a typed wrapper convertible to one. The hosting activity is available
/// through [`ACTIVITY`].
pub fn native_view<T>(
    create: impl FnOnce(&mut SetupContext) -> T + 'static,
) -> NativeView<JavaObject, T>
where
    T: Into<JavaObject> + Clone + 'static,
{
    NativeView::from_factory(create, Into::into, &VIEW_REGISTRY_KEY)
}
