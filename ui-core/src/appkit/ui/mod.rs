use crate::widgets::{NativeView, NativeViewRegistry};
use kale_core::{ContextKey, SetupContext};
use objc2::rc::Retained;
use objc2_app_kit::NSView;
use std::rc::Rc;

mod accessibility;
pub mod button;
pub mod canvas;
pub mod divider;
mod drawer;
mod file_picker;
pub mod flex;
pub use flex::invalidate_layout;
pub mod image_codec;
pub mod image_view;
pub mod label;
pub mod list_view;
mod menu_bar;
mod navigation_stack;
mod overlay;
pub mod picker;
pub mod platform;
pub mod pressable;
pub mod progress_indicator;
pub mod scroll_view;
pub mod secure_input;
pub mod slider;
pub mod stack;
mod surface;
mod tab_view;
pub mod text_view;
pub mod toggle;
mod tray;
pub mod window;
pub use window::{host_child, mount_pane, pane};

static VIEW_REGISTRY_KEY: ContextKey<Rc<dyn NativeViewRegistry<Retained<NSView>>>> =
    ContextKey::new();

/// Creates an AppKit view once per mount on the UI thread. The factory can
/// install listeners and register their removal with [`SetupContext::on_cleanup`].
/// The resulting component keeps the concrete handle for `.bind(...)` and
/// registers the base view with the nearest Kale container.
/// Call [`invalidate_layout`] after changing the view's natural size.
pub fn native_view<T>(
    create: impl FnOnce(&mut SetupContext) -> Retained<T> + 'static,
) -> NativeView<Retained<NSView>, Retained<T>>
where
    T: objc2::ClassType + AsRef<NSView> + 'static,
{
    NativeView::from_factory(create, |view| Retained::from(&*view), &VIEW_REGISTRY_KEY)
}
