use crate::widgets::{Color, VectorAsset, WithModifier};
use kale_core::{Component, Signal};

/// Visual emphasis for a native button.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ButtonRole {
    #[default]
    Default,
    Primary,
    Destructive,
    Plain,
}

pub trait Button: Component + WithModifier + Sized + 'static {
    fn new(title: impl Signal<Value = String> + 'static, on_click: impl Fn() + 'static) -> Self;

    /// Displays a bundled vector icon on the button, tinted to match the
    /// button's foreground across normal, hover, pressed, and disabled states.
    ///
    /// When the button's title is empty (`""`), the button renders in compact
    /// icon-only mode. Pair icon-only buttons with
    /// [`Accessibility::label`](crate::widgets::Accessibility::label) and
    /// [`CommonModifiers::tooltip`](crate::widgets::CommonModifiers::tooltip).
    fn icon(self, asset: impl Signal<Value = VectorAsset> + 'static) -> Self;

    fn enabled(self, value: impl Signal<Value = bool> + 'static) -> Self;

    fn role(self, role: ButtonRole) -> Self;

    /// Explicit accent color for [`ButtonRole::Primary`].
    ///
    /// Overrides [`Theme::colors.accent`](crate::widgets::Theme) when set.
    /// Other roles keep their native treatment.
    fn accent(self, color: impl Signal<Value = Color> + 'static) -> Self;
}

/// Scales a [`VectorAsset`]'s intrinsic dimensions to fit within `target`
/// logical pixels while preserving its aspect ratio.
#[cfg_attr(
    not(any(
        test,
        feature = "appkit",
        feature = "uikit",
        feature = "android",
        feature = "gtk",
        feature = "winui",
    )),
    allow(dead_code)
)]
pub(crate) fn button_icon_size(asset: VectorAsset, target: f32) -> (f32, f32) {
    if asset.width > 0.0 && asset.height > 0.0 {
        let scale = target / asset.width.max(asset.height);
        (
            (asset.width * scale).max(1.0),
            (asset.height * scale).max(1.0),
        )
    } else {
        (target, target)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asset(width: f32, height: f32) -> VectorAsset {
        VectorAsset {
            name: "kale_test_icon",
            width,
            height,
            light_bytes: None,
            dark_bytes: None,
            light_pdf_bytes: None,
            dark_pdf_bytes: None,
        }
    }

    #[test]
    fn button_icon_size_scales_preserving_aspect_ratio() {
        assert_eq!(button_icon_size(asset(24.0, 24.0), 16.0), (16.0, 16.0));
        assert_eq!(button_icon_size(asset(32.0, 16.0), 16.0), (16.0, 8.0));
        assert_eq!(button_icon_size(asset(12.0, 24.0), 16.0), (8.0, 16.0));
        assert_eq!(button_icon_size(asset(0.0, 0.0), 16.0), (16.0, 16.0));
    }
}
