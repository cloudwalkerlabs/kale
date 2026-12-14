use crate::widgets::scroll_view::host_content;
use crate::widgets::{self, NativePressable};
use naui_winui3::Microsoft::UI::Xaml::{Automation::AutomationProperties, Controls::Button};
use reactive_core::{Component, SetupContext, Signal};

pub type Pressable = NativePressable<super::NativeViewHandle, Button>;

impl widgets::Pressable for Pressable {
    fn new<C: Component + 'static>(
        content: impl FnOnce(&mut SetupContext) -> C + 'static,
        on_press: impl Fn() + 'static,
    ) -> Self {
        let view = <super::button::Button as widgets::Button>::new("", on_press).into_native_view();
        NativePressable::from_view(view.bind_setup(move |button, ctx| {
            super::button::apply_style(&button, "SubtleButtonStyle");
            super::ignore_error(button.SetHorizontalAlignment(
                naui_winui3::Microsoft::UI::Xaml::HorizontalAlignment::Stretch,
            ));
            super::ignore_error(button.SetPadding(Default::default()));
            super::ignore_error(button.SetHorizontalContentAlignment(
                naui_winui3::Microsoft::UI::Xaml::HorizontalAlignment::Stretch,
            ));
            host_content::<super::platform::WinUI, C>(ctx, content, |child| {
                super::ignore_error(button.SetContent(&child));
            });
        }))
    }

    fn enabled(self, enabled: impl Signal<Value = bool> + 'static) -> Self {
        self.bind_state("enabled", enabled, |button, enabled| {
            super::ignore_error(button.SetIsEnabled(enabled));
        })
    }

    fn selected(self, selected: impl Signal<Value = bool> + 'static) -> Self {
        self.bind_state("selected", selected, |button, selected| {
            // UIA exposes status on the existing Invoke button peer.
            let status = super::hstring(if selected { "Selected" } else { "" });
            super::ignore_error(AutomationProperties::SetItemStatus(button, &status));
        })
    }
}
