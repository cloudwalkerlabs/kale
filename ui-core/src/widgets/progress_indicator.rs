use crate::widgets::Color;
use kale_core::{Component, Signal};

pub trait ProgressIndicator: Component + Sized + 'static {
    fn new_bar(value: impl Signal<Value = usize> + 'static) -> Self;
    fn new_spinner() -> Self;

    /// Tints the determinate bar fill or indeterminate spinner with `color`.
    fn color(self, color: impl Signal<Value = Color> + 'static) -> Self;
}
