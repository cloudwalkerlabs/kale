use crate::widgets::scroll_view::host_content;
use crate::widgets::{self, NativePressable, NativeView};
#[allow(deprecated)]
use gtk4::prelude::StyleContextExt;
use gtk4::prelude::*;
use reactive_core::{Component, SetupContext, Signal};
use std::cell::OnceCell;

thread_local! {
    static PRESSABLE_STYLE: OnceCell<gtk4::CssProvider> = const { OnceCell::new() };
}

fn style_pressable(button: &gtk4::Button) {
    PRESSABLE_STYLE.with(|style| {
        let provider = style.get_or_init(|| {
            let provider = gtk4::CssProvider::new();
            provider.load_from_string(
                "button.reactive-pressable { padding: 0; min-width: 0; min-height: 0; border-width: 0; }
                 button.reactive-pressable:disabled {
                     color: inherit; background: transparent; box-shadow: none; opacity: 1;
                 }
                 button.reactive-pressable:disabled label,
                 button.reactive-pressable:disabled image { color: inherit; opacity: 1; }",
            );
            gtk4::style_context_add_provider_for_display(
                &button.display(),
                &provider,
                gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION - 1,
            );
            provider
        });
        #[allow(deprecated)]
        button.style_context().add_provider(provider, gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION);
    });
    button.add_css_class("flat");
    button.add_css_class("reactive-pressable");
}

pub type Pressable = NativePressable<gtk4::Widget, gtk4::Button>;

impl widgets::Pressable for Pressable {
    fn new<C: Component + 'static>(
        content: impl FnOnce(&mut SetupContext) -> C + 'static,
        on_press: impl Fn() + 'static,
    ) -> Self {
        NativePressable::with_handler(on_press, |on_press| {
            NativeView::from_parts(
                move |ctx| {
                    let button = gtk4::Button::new();
                    style_pressable(&button);
                    button.connect_clicked(move |_| on_press());
                    host_content::<super::platform::Gtk, C>(ctx, content, |child| {
                        button.set_child(Some(&child));
                    });
                    button
                },
                |button| button.upcast(),
                |_, _| {},
                Default::default(),
                &super::VIEW_REGISTRY_KEY,
            )
        })
    }

    fn enabled(self, enabled: impl Signal<Value = bool> + 'static) -> Self {
        self.bind_enabled(enabled, |button, enabled| button.set_sensitive(enabled))
    }

    fn selected(self, selected: impl Signal<Value = bool> + 'static) -> Self {
        self.bind_state("selected", selected, |button, selected| {
            button.update_state(&[gtk4::accessible::State::Selected(Some(selected))]);
        })
    }
}
