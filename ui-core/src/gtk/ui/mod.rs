use crate::widgets::{NativeView, NativeViewRegistry};
use gtk4::Widget;
use gtk4::prelude::WidgetExt;
use kale_core::{ContextKey, SetupContext};
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};

mod accessibility;
pub mod button;
pub mod canvas;
pub mod divider;
mod drawer;
pub mod flex;
// mod gtk_view;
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
pub mod text_input;
pub mod toggle;
mod tray;
pub mod window;

pub(crate) static VIEW_REGISTRY_KEY: ContextKey<Rc<dyn NativeViewRegistry<Widget>>> =
    ContextKey::new();

/// Attaches a display-scoped [`gtk4::CssProvider`] targeted at a unique CSS
/// class added to `widget`, and removes the provider when the component cleans
/// up. Unlike per-widget `style_context().add_provider`, display providers
/// cascade into child CSS nodes (such as `scale > trough > highlight` and
/// `progressbar > trough > progress`).
pub(super) fn attach_scoped_css(
    ctx: &SetupContext,
    widget: &impl WidgetExt,
    prefix: &str,
) -> (String, gtk4::CssProvider) {
    static NEXT_ID: AtomicUsize = AtomicUsize::new(1);
    let class = format!("kale-{prefix}-{}", NEXT_ID.fetch_add(1, Ordering::Relaxed));
    widget.add_css_class(&class);
    let provider = gtk4::CssProvider::new();
    if let Some(display) = gtk4::gdk::Display::default() {
        gtk4::style_context_add_provider_for_display(
            &display,
            &provider,
            gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
        let cleanup_provider = provider.clone();
        ctx.on_cleanup(move || {
            gtk4::style_context_remove_provider_for_display(&display, &cleanup_provider);
        });
    }
    (class, provider)
}

/// Creates a GTK widget once per mount on the UI thread. The factory can
/// install listeners and register their removal with [`SetupContext::on_cleanup`].
/// The resulting component keeps the concrete handle for `.bind(...)` and
/// registers the base view with the nearest Kale container.
pub fn native_view<T>(
    create: impl FnOnce(&mut SetupContext) -> T + 'static,
) -> NativeView<Widget, T>
where
    T: gtk4::prelude::IsA<Widget> + Clone + 'static,
{
    NativeView::from_factory(create, gtk4::prelude::Cast::upcast, &VIEW_REGISTRY_KEY)
}
