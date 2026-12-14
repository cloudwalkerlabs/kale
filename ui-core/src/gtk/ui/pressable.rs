use crate::widgets::scroll_view::host_content;
use crate::widgets::{self, NativePressable, NativeView};
use gtk4::prelude::*;
use reactive_core::{Component, SetupContext, Signal};

pub type Pressable = NativePressable<gtk4::Widget, gtk4::Button>;

impl widgets::Pressable for Pressable {
    fn new<C: Component + 'static>(
        content: impl FnOnce(&mut SetupContext) -> C + 'static,
        on_press: impl Fn() + 'static,
    ) -> Self {
        NativePressable::from_view(NativeView::from_parts(
            move |ctx| {
                let button = gtk4::Button::new();
                button.add_css_class("flat");
                button.connect_clicked(move |button| {
                    if button.is_sensitive() {
                        on_press();
                    }
                });
                host_content::<super::platform::Gtk, C>(ctx, content, |child| {
                    button.set_child(Some(&child));
                });
                button
            },
            |button| button.upcast(),
            |_, _| {},
            Default::default(),
            &super::VIEW_REGISTRY_KEY,
        ))
    }

    fn enabled(self, enabled: impl Signal<Value = bool> + 'static) -> Self {
        self.bind_state("enabled", enabled, |button, enabled| {
            button.set_sensitive(enabled)
        })
    }

    fn selected(self, selected: impl Signal<Value = bool> + 'static) -> Self {
        self.bind_state("selected", selected, |button, selected| {
            button.update_state(&[gtk4::accessible::State::Selected(Some(selected))]);
        })
    }
}
