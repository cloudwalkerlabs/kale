use crate::widgets::{Color, HorizontalAlignment, LayoutDirection, TextStyle, WithModifier};
use kale_core::{Component, Signal};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextAlignment {
    Leading,
    Center,
    Trailing,
}

impl TextAlignment {
    /// Resolves a logical alignment against `direction` into a physical horizontal edge.
    #[allow(dead_code)]
    pub(crate) fn resolve(self, direction: LayoutDirection) -> HorizontalAlignment {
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

/// Typeface family used for text rendering.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum FontFamily {
    /// The platform's default UI typeface.
    #[default]
    System,
    /// The platform's built-in system monospace typeface.
    Monospace,
}

impl Signal for FontFamily {
    type Value = Self;

    fn read(&self) -> Self {
        *self
    }
}

/// One status update. Change the revision for each new event, even when its
/// visible text matches the previous event. Empty text clears the label.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StatusText {
    pub revision: u64,
    pub text: String,
}

pub trait Label: Component + WithModifier + Sized + 'static {
    fn new(text: impl Signal<Value = String> + 'static) -> Self;
    /// A label that announces each new nonempty status revision.
    /// The label remains available to normal assistive-technology navigation.
    fn status(status: impl Signal<Value = StatusText> + 'static) -> Self {
        Self::new(move || status.read().text)
    }

    fn color(self, color: impl Signal<Value = Color> + 'static) -> Self;
    /// Limits wrapping and adds a trailing ellipsis when text is truncated.
    /// `None` allows the label to use as many lines as it needs.
    fn max_lines(self, lines: impl Signal<Value = Option<usize>> + 'static) -> Self;
    fn font_size(self, size: impl Signal<Value = f64> + 'static) -> Self;
    fn font_weight(self, weight: impl Signal<Value = FontWeight> + 'static) -> Self;
    /// Selects the typeface family (`System` or `Monospace`).
    fn font_family(self, family: impl Signal<Value = FontFamily> + 'static) -> Self;
    /// Applies a [`TextStyle`]'s size, weight, and font family together.
    fn text_style(self, style: impl Signal<Value = TextStyle> + 'static) -> Self {
        let style = std::rc::Rc::new(style);
        let size = style.clone();
        let weight = style.clone();
        self.font_size(move || size.read().font_size)
            .font_weight(move || weight.read().font_weight)
            .font_family(move || style.read().font_family)
    }
    fn alignment(self, alignment: impl Signal<Value = TextAlignment> + 'static) -> Self;
    /// Allows the user to select and copy text natively.
    /// Defaults to `false` to preserve lightweight label behavior.
    fn selectable(self, selectable: impl Signal<Value = bool> + 'static) -> Self;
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
