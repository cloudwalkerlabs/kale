use super::{ColorScheme, EdgeInsets, Key, KeyModifiers, Point};
use kale_core::{BoxedComponent, Component, ContextKey, Signal};
use std::marker::PhantomData;
use std::rc::Rc;

/// Areas occupied by system UI, in logical pixels (Android dp or UIKit points).
/// The keyboard overlap and safe area are measured from the edges of the
/// viewport described by the context that supplies them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WindowInsets {
    pub safe_area: EdgeInsets,
    pub ime: EdgeInsets,
}

/// Logical size (in logical pixels: Apple points, Android dp, GTK pixels, or
/// WinUI DIPs). [`CONTENT_BOUNDS`] uses this for a host's safe-area-adjusted
/// viewport. [`BoxWithBounds`](super::BoxWithBounds) uses it for its local
/// content allocation inside any padding.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ContentBounds {
    pub width: f32,
    pub height: f32,
}

impl ContentBounds {
    pub const ZERO: Self = Self {
        width: 0.0,
        height: 0.0,
    };

    pub const fn new(width: f32, height: f32) -> Self {
        Self { width, height }
    }

    /// Clamps negative or non-finite dimensions to `0.0` so `PartialEq`
    /// comparisons stay well-behaved for reactive deduplication.
    pub fn sanitized(width: f32, height: f32) -> Self {
        let clean = |v: f32| if v.is_finite() && v > 0.0 { v } else { 0.0 };
        Self {
            width: clean(width),
            height: clean(height),
        }
    }
}

/// Reactive logical size of the nearest window, navigation screen, or tab
/// page's safe-area-adjusted content viewport.
///
/// Native hosts coalesce geometry changes and publish them outside native
/// layout passes (and on AppKit, outside active live-resize tracking) so
/// subscribers can safely switch structural layouts across breakpoints.
pub static CONTENT_BOUNDS: ContextKey<ContentBounds> = ContextKey::new();

/// Reactive insets of the nearest window. Desktop windows report zero insets.
pub static WINDOW_INSETS: ContextKey<WindowInsets> = ContextKey::new();

/// Reactive system UI overlap at the nearest window, navigation screen, or
/// tab page's content viewport. Edges already reserved by a native host are
/// excluded. Desktop content has zero insets.
pub static CONTENT_INSETS: ContextKey<WindowInsets> = ContextKey::new();

impl WindowInsets {
    #[cfg(any(test, target_os = "android", target_os = "ios"))]
    pub(crate) fn after_padding(self, padding: EdgeInsets) -> Self {
        let inset = |edges: EdgeInsets| EdgeInsets {
            top: edges.top.saturating_sub(padding.top),
            right: edges.right.saturating_sub(padding.right),
            bottom: edges.bottom.saturating_sub(padding.bottom),
            left: edges.left.saturating_sub(padding.left),
        };
        Self {
            safe_area: inset(self.safe_area),
            ime: inset(self.ime),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fitting_content_to_the_safe_area_leaves_only_keyboard_overlap() {
        let insets = WindowInsets {
            safe_area: EdgeInsets {
                top: 59,
                right: 12,
                bottom: 34,
                left: 12,
            },
            ime: EdgeInsets {
                bottom: 300,
                ..Default::default()
            },
        };

        assert_eq!(insets.after_padding(EdgeInsets::default()), insets);
        assert_eq!(
            insets.after_padding(insets.safe_area),
            WindowInsets {
                safe_area: EdgeInsets::default(),
                ime: EdgeInsets {
                    bottom: 266,
                    ..Default::default()
                },
            },
        );
    }

    #[test]
    fn content_bounds_sanitizes_negative_and_non_finite_values() {
        assert_eq!(
            ContentBounds::sanitized(1180.0, 720.0),
            ContentBounds::new(1180.0, 720.0)
        );
        assert_eq!(
            ContentBounds::sanitized(-10.0, f32::NAN),
            ContentBounds::ZERO
        );
        assert_eq!(
            ContentBounds::sanitized(f32::INFINITY, 500.0),
            ContentBounds::new(0.0, 500.0)
        );
    }
}

/// A native input event observed by a window before normal widget dispatch.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum InputEvent {
    Key {
        /// Logical shortcut key when available, including for modified keys.
        key: Option<Key>,
        /// Platform-specific hardware key code.
        code: u32,
        modifiers: KeyModifiers,
        /// True for key-down (including repeats), false for key-up.
        pressed: bool,
    },
    Pointer {
        phase: PointerPhase,
        /// Logical pixels from the top-left of the window, before safe-area padding.
        position: Point,
        /// Opaque identifier for the duration of a contact. Zero for a
        /// mouse on platforms that do not assign it a contact ID.
        id: usize,
        /// Mouse button associated with the event, when available.
        button: Option<PointerButton>,
    },
    /// Native scroll increments. Positive values scroll right and down.
    /// Units depend on the device and platform.
    Scroll { delta: Point },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerPhase {
    Down,
    Move,
    Up,
    Cancel,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerButton {
    Primary,
    Secondary,
    Middle,
    Other,
}

pub(crate) type InputHandler = Rc<dyn Fn(InputEvent)>;

pub struct CommonWindow<N> {
    #[allow(dead_code)] // Unused in builds without a backend.
    pub(crate) on_input: Option<InputHandler>,
    pub(crate) title: Box<dyn Signal<Value = String>>,
    pub(crate) child: BoxedComponent,
    pub(crate) phantom_data: PhantomData<N>,
    #[cfg_attr(not(any(target_os = "android", target_os = "ios")), allow(dead_code))]
    pub(crate) edge_to_edge: bool,
    // Android ignores it: the activity decides the window size.
    #[cfg_attr(target_os = "android", allow(dead_code))]
    pub(crate) initial_size: (f32, f32),
    #[cfg_attr(any(target_os = "android", target_os = "ios"), allow(dead_code))]
    pub(crate) on_close_request: Option<Rc<dyn Fn() -> bool>>,
    #[allow(dead_code)] // Unused in builds without a backend.
    pub(crate) color_scheme_override: Option<Box<dyn Signal<Value = Option<ColorScheme>>>>,
}

pub trait Window: Component + Sized + 'static {
    fn new(
        title: impl Signal<Value = String> + 'static,
        child: impl Component + 'static,
        width: f32,
        height: f32,
    ) -> Self;

    /// Allows the window's direct content to extend under the system bars.
    /// Read [`CONTENT_INSETS`] to inset interactive elements as needed.
    fn edge_to_edge(self, enabled: bool) -> Self;

    /// Observes native input routed to this window, including input handled
    /// by child controls. The callback runs on the UI thread and cannot consume
    /// events. Keyboard events describe hardware input. For text and IME edits,
    /// observe the [`TextEditor`](super::TextEditor).
    fn on_input(self, handler: impl Fn(InputEvent) + 'static) -> Self;

    /// Intercepts a user-initiated close on desktop windows. Return `true` to
    /// allow the window to close, or `false` to keep it open (for example while
    /// prompting to save unsaved changes). Ignored on mobile.
    fn on_close_request(self, handler: impl Fn() -> bool + 'static) -> Self;

    /// Overrides the native light/dark appearance of this window and its
    /// native chrome, alerts, and sheets live without restarting the app.
    ///
    /// `Some(ColorScheme::Light)` and `Some(ColorScheme::Dark)` force that
    /// appearance; `None` returns to following the operating system scheme.
    ///
    /// GTK shares native appearance across the display. The most recent
    /// active override controls native styling for all windows.
    fn color_scheme_override(
        self,
        scheme: impl Signal<Value = Option<ColorScheme>> + 'static,
    ) -> Self;
}

impl<N> Window for CommonWindow<N>
where
    Self: Component + Sized + 'static,
{
    fn new(
        title: impl Signal<Value = String> + 'static,
        child: impl Component + 'static,
        width: f32,
        height: f32,
    ) -> Self {
        Self {
            title: Box::new(title),
            child: Box::new(child),
            initial_size: (width, height),
            phantom_data: Default::default(),
            edge_to_edge: false,
            on_close_request: None,
            on_input: None,
            color_scheme_override: None,
        }
    }

    fn edge_to_edge(mut self, enabled: bool) -> Self {
        self.edge_to_edge = enabled;
        self
    }

    fn on_input(mut self, handler: impl Fn(InputEvent) + 'static) -> Self {
        self.on_input = Some(Rc::new(handler));
        self
    }

    fn on_close_request(mut self, handler: impl Fn() -> bool + 'static) -> Self {
        self.on_close_request = Some(Rc::new(handler));
        self
    }

    fn color_scheme_override(
        mut self,
        scheme: impl Signal<Value = Option<ColorScheme>> + 'static,
    ) -> Self {
        self.color_scheme_override = Some(Box::new(scheme));
        self
    }
}
