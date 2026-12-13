use crate::widgets::{Color, WithModifier};
use reactive_core::{Component, Signal};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextAlignment {
    Leading,
    Center,
    Trailing,
}

#[cfg(any(
    test,
    feature = "appkit",
    feature = "uikit",
    feature = "gtk",
    feature = "winui"
))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HorizontalAlignment {
    Left,
    Center,
    Right,
}

impl TextAlignment {
    /// Resolves a logical alignment against `direction` into a physical horizontal edge.
    #[cfg(any(
        test,
        feature = "appkit",
        feature = "uikit",
        feature = "gtk",
        feature = "winui"
    ))]
    pub(crate) fn resolve(self, direction: crate::widgets::LayoutDirection) -> HorizontalAlignment {
        use crate::widgets::LayoutDirection;
        match (self, direction) {
            (Self::Center, _) => HorizontalAlignment::Center,
            (Self::Leading, LayoutDirection::Ltr) | (Self::Trailing, LayoutDirection::Rtl) => {
                HorizontalAlignment::Left
            }
            (Self::Trailing, LayoutDirection::Ltr) | (Self::Leading, LayoutDirection::Rtl) => {
                HorizontalAlignment::Right
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum FontWeight {
    #[default]
    Regular = 400,
    Medium = 500,
    Semibold = 600,
    Bold = 700,
}

pub trait Label: Component + WithModifier + Sized + 'static {
    fn new(text: impl Signal<Value = String> + 'static) -> Self;
    fn color(self, color: impl Signal<Value = Color> + 'static) -> Self;
    /// Limits wrapping and adds a trailing ellipsis when text is truncated.
    /// `None` allows the label to use as many lines as it needs.
    fn max_lines(self, lines: impl Signal<Value = Option<usize>> + 'static) -> Self;
    fn font_size(self, size: impl Signal<Value = f64> + 'static) -> Self;
    fn font_weight(self, weight: impl Signal<Value = FontWeight> + 'static) -> Self;
    fn alignment(self, alignment: impl Signal<Value = TextAlignment> + 'static) -> Self;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::widgets::LayoutDirection;

    #[test]
    fn text_alignment_resolves_for_ltr_and_rtl() {
        assert_eq!(
            TextAlignment::Leading.resolve(LayoutDirection::Ltr),
            HorizontalAlignment::Left
        );
        assert_eq!(
            TextAlignment::Center.resolve(LayoutDirection::Ltr),
            HorizontalAlignment::Center
        );
        assert_eq!(
            TextAlignment::Trailing.resolve(LayoutDirection::Ltr),
            HorizontalAlignment::Right
        );

        assert_eq!(
            TextAlignment::Leading.resolve(LayoutDirection::Rtl),
            HorizontalAlignment::Right
        );
        assert_eq!(
            TextAlignment::Center.resolve(LayoutDirection::Rtl),
            HorizontalAlignment::Center
        );
        assert_eq!(
            TextAlignment::Trailing.resolve(LayoutDirection::Rtl),
            HorizontalAlignment::Left
        );
    }
}
