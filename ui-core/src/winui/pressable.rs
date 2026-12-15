use crate::widgets::scroll_view::host_content;
use crate::widgets::{self, NativePressable};
use naui_winui3::Microsoft::UI::Xaml::{
    Automation::AutomationProperties, Controls::Button, Markup::XamlReader, ResourceDictionary,
};
use reactive_core::{Component, SetupContext, Signal};
use std::cell::OnceCell;
use windows::Foundation::PropertyValue;
use windows_core::{IInspectable, Interface};

pub type Pressable = NativePressable<super::NativeViewHandle, Button>;

struct ThemeBrushes {
    key: IInspectable,
    entries: Vec<(IInspectable, IInspectable)>,
}

thread_local! {
    static DISABLED_BRUSHES: OnceCell<windows_core::Result<Vec<ThemeBrushes>>> = const { OnceCell::new() };
}

fn bind_disabled_brushes(button: &Button) -> windows_core::Result<()> {
    let themes = button.Resources()?.ThemeDictionaries()?;
    DISABLED_BRUSHES.with(|cache| {
        let brushes_by_theme = cache
            .get_or_init(load_theme_brushes)
            .as_ref()
            .map_err(Clone::clone)?;
        for theme in brushes_by_theme {
            // WinUI allows a ResourceDictionary to belong to only one owner.
            // Reuse the brushes while giving each button its own dictionaries.
            let dictionary = ResourceDictionary::new()?;
            for (key, brush) in &theme.entries {
                dictionary.Insert(key, brush)?;
            }
            themes.Insert(&theme.key, &dictionary.cast::<IInspectable>()?)?;
        }
        Ok(())
    })
}

fn load_theme_brushes() -> windows_core::Result<Vec<ThemeBrushes>> {
    let themes = load_disabled_brushes()?.ThemeDictionaries()?;
    ["Light", "Dark", "HighContrast"]
        .into_iter()
        .map(|name| {
            let key = PropertyValue::CreateString(&super::hstring(name))?;
            let dictionary = themes.Lookup(&key)?.cast::<ResourceDictionary>()?;
            let entries = [
                "SubtleButtonBackgroundDisabled",
                "SubtleButtonBorderBrushDisabled",
                "SubtleButtonForegroundDisabled",
            ]
            .into_iter()
            .map(|name| {
                let key = PropertyValue::CreateString(&super::hstring(name))?;
                let brush = dictionary.Lookup(&key)?;
                Ok((key, brush))
            })
            .collect::<windows_core::Result<_>>()?;
            Ok(ThemeBrushes { key, entries })
        })
        .collect()
}

fn load_disabled_brushes() -> windows_core::Result<ResourceDictionary> {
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
    XamlReader::Load(&super::hstring(xaml))?.cast()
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
