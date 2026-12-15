use crate::widgets::scroll_view::host_content;
use crate::widgets::{self, NativePressable};
use naui_winui3::Microsoft::UI::Xaml::{
    Automation::AutomationProperties, Controls::Button, Markup::XamlReader, ResourceDictionary,
};
use reactive_core::{Component, SetupContext, Signal};
use windows_core::Interface;

pub type Pressable = NativePressable<super::NativeViewHandle, Button>;

fn bind_disabled_brushes(button: &Button) -> windows_core::Result<()> {
    // Resolve the same brushes as the normal SubtleButton template in each theme.
    // WinUI reevaluates the template's ThemeResource references on theme changes.
    let xaml = r#"
        <ResourceDictionary xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation"
                            xmlns:x="http://schemas.microsoft.com/winfx/2006/xaml">
            <ResourceDictionary.ThemeDictionaries>
                <ResourceDictionary x:Key="Light">
                    <SolidColorBrush x:Key="SubtleButtonBackgroundDisabled" Color="Transparent"/>
                    <SolidColorBrush x:Key="SubtleButtonBorderBrushDisabled" Color="Transparent"/>
                    <SolidColorBrush x:Key="SubtleButtonForegroundDisabled" Color="{ThemeResource TextFillColorPrimary}"/>
                </ResourceDictionary>
                <ResourceDictionary x:Key="Dark">
                    <SolidColorBrush x:Key="SubtleButtonBackgroundDisabled" Color="Transparent"/>
                    <SolidColorBrush x:Key="SubtleButtonBorderBrushDisabled" Color="Transparent"/>
                    <SolidColorBrush x:Key="SubtleButtonForegroundDisabled" Color="{ThemeResource TextFillColorPrimary}"/>
                </ResourceDictionary>
                <ResourceDictionary x:Key="HighContrast">
                    <SolidColorBrush x:Key="SubtleButtonBackgroundDisabled" Color="{ThemeResource SystemColorButtonFaceColor}"/>
                    <SolidColorBrush x:Key="SubtleButtonBorderBrushDisabled" Color="{ThemeResource SystemColorButtonTextColor}"/>
                    <SolidColorBrush x:Key="SubtleButtonForegroundDisabled" Color="{ThemeResource SystemColorButtonTextColor}"/>
                </ResourceDictionary>
            </ResourceDictionary.ThemeDictionaries>
        </ResourceDictionary>
    "#;
    let resources = XamlReader::Load(&super::hstring(xaml))?.cast::<ResourceDictionary>()?;
    button.Resources()?.MergedDictionaries()?.Append(&resources)
}

impl widgets::Pressable for Pressable {
    fn new<C: Component + 'static>(
        content: impl FnOnce(&mut SetupContext) -> C + 'static,
        on_press: impl Fn() + 'static,
    ) -> Self {
        NativePressable::with_handler(on_press, |on_press| {
            let view =
                <super::button::Button as widgets::Button>::new("", on_press).into_native_view();
            view.bind_setup(move |button, ctx| {
                super::button::apply_style(&button, "SubtleButtonStyle");
                super::ignore_error(bind_disabled_brushes(&button));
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
            })
        })
    }

    fn enabled(self, enabled: impl Signal<Value = bool> + 'static) -> Self {
        self.bind_enabled(enabled, |button, enabled| {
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
