use crate::widgets::scroll_view::host_content;
use crate::widgets::{self, NativePressable};
use gtk4::prelude::*;
use reactive_core::{Component, SetupContext, Signal};

pub type Pressable = NativePressable<gtk4::Widget, gtk4::Button>;

impl widgets::Pressable for Pressable {
    fn new<C: Component + 'static>(
        content: impl FnOnce(&mut SetupContext) -> C + 'static,
        on_press: impl Fn() + 'static,
    ) -> Self {
        let view = <super::button::Button as widgets::Button>::new("", on_press).into_native_view();
        NativePressable::from_view(view.bind_setup(move |button, ctx| {
            button.add_css_class("flat");
            host_content::<super::platform::Gtk, C>(ctx, content, |child| {
                button.set_child(Some(&child));
            });
        }))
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
