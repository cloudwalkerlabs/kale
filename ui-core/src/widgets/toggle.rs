use crate::widgets::{Color, WithModifier};
use kale_core::{Component, Signal};

/// A native switch backed by application state.
pub trait Toggle: Component + WithModifier + Sized + 'static {
    /// Calls `on_change` for user interaction. Signal updates update the view
    /// without calling it.
    fn new(
        checked: impl Signal<Value = bool> + 'static,
        on_change: impl Fn(bool) + 'static,
    ) -> Self;

    fn enabled(self, enabled: impl Signal<Value = bool> + 'static) -> Self;

    /// Explicit accent color for the checked switch track.
    ///
    /// Overrides [`Theme::colors.accent`](crate::widgets::Theme) when set.
    fn accent(self, color: impl Signal<Value = Color> + 'static) -> Self;
}
