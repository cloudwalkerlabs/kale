use std::ops::Range;

use crate::widgets::Color;
use kale_core::{Component, Signal};

pub trait Slider: Component + Sized + 'static {
    fn new(
        value: impl Signal<Value = usize> + 'static,
        range: impl Signal<Value = Range<usize>> + 'static,
        on_change: impl Fn(usize) + 'static,
    ) -> Self;

    /// Explicit accent color for the active slider track.
    ///
    /// Overrides [`Theme::colors.accent`](crate::widgets::Theme) when set.
    fn accent(self, color: impl Signal<Value = Color> + 'static) -> Self;
}
