use crate::widgets::{NativeView, NativeViewRegistry};
use kale_core::{ContextKey, SetupContext, Signal};
use objc2::rc::Retained;
use objc2_ui_kit::{UIView, UIWindowScene};
use std::rc::Rc;

mod accessibility;
pub mod button;
pub mod canvas;
mod controller_host;
pub mod divider;
mod drawer;
pub mod flex;
pub use flex::invalidate_layout;
pub mod image;
pub mod label;
pub mod list;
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
pub mod window;

pub(crate) static VIEW_REGISTRY_KEY: ContextKey<Rc<dyn NativeViewRegistry<Retained<UIView>>>> =
    ContextKey::new();

/// The `UIWindowScene` the component tree was set up for, provided at the
/// root of the tree when a scene connects.
pub static WINDOW_SCENE: ContextKey<Retained<UIWindowScene>> = ContextKey::new();

pub(crate) fn window_scene(ctx: &SetupContext) -> Retained<UIWindowScene> {
    ctx.use_context(&WINDOW_SCENE)
        .expect("component must be set up under a connected UIWindowScene")
        .read()
}

/// Creates a UIKit view once per mount on the UI thread. The factory can
/// install listeners and register their removal with [`SetupContext::on_cleanup`].
/// The resulting component keeps the concrete handle for `.bind(...)` and
/// registers the base view with the nearest Kale container.
/// Call [`invalidate_layout`] after changing the view's natural size.
pub fn native_view<T>(
    create: impl FnOnce(&mut SetupContext) -> Retained<T> + 'static,
) -> NativeView<Retained<UIView>, Retained<T>>
where
    T: objc2::ClassType + AsRef<UIView> + 'static,
{
    NativeView::from_factory(create, |view| Retained::from(&*view), &VIEW_REGISTRY_KEY)
}
