use super::{ColorScheme, EdgeInsets, FocusHandle, Key, KeyModifiers, Point};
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

impl Signal for ContentBounds {
    type Value = Self;

    fn read(&self) -> Self {
        *self
    }
}

/// Reactive logical size of the nearest window, navigation screen, tab
/// page, or native pane's safe-area-adjusted content viewport.
///
/// Native hosts coalesce geometry changes and publish them outside native
/// layout passes (and on AppKit, outside active live-resize tracking) so
/// subscribers can safely switch structural layouts across breakpoints.
pub static CONTENT_BOUNDS: ContextKey<ContentBounds> = ContextKey::new();

/// Reactive insets of the nearest window. Desktop windows report zero insets.
pub static WINDOW_INSETS: ContextKey<WindowInsets> = ContextKey::new();

/// Reactive system UI overlap at the nearest window, navigation screen, tab
/// page, or native pane's content viewport. Edges already reserved by a native host are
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
    fn window_icon_checks_dimensions_and_pixel_count() {
        let icon = WindowIcon::rgba(1, 1, vec![10, 20, 30, 255]).unwrap();
        assert_eq!(icon.width(), 1);
        assert_eq!(icon.height(), 1);
        assert_eq!(icon.pixels(), &[10, 20, 30, 255]);
        assert_eq!(Some(icon.clone()).read(), Some(icon));
        assert!(WindowIcon::rgba(0, 1, vec![]).is_none());
        assert!(WindowIcon::rgba(2, 1, vec![0; 4]).is_none());
        assert!(WindowIcon::rgba(u32::MAX, u32::MAX, vec![]).is_none());
    }

    #[test]
    fn bind_icon_deduplicates_equal_values() {
        use kale_core::{ReactiveScope, SetupContext};
        use std::cell::Cell;
        use std::task::{Context, Waker};

        let scope = ReactiveScope::new();
        let ctx = SetupContext::new_root(&scope);
        let unrelated = ctx.create_signal(0u32);
        let first = WindowIcon::rgba(1, 1, vec![1, 2, 3, 255]).unwrap();
        let second = WindowIcon::rgba(1, 1, vec![9, 8, 7, 255]).unwrap();
        let selected = ctx.create_signal(Some(first.clone()));
        let updates = Rc::new(Cell::new(0usize));

        let mut props = DesktopWindowProps {
            icon: Some(Box::new({
                let unrelated = unrelated.clone();
                let selected = selected.clone();
                move || {
                    let _ = unrelated.read();
                    selected.read()
                }
            })),
            ..Default::default()
        };
        props.bind_icon(&ctx, {
            let updates = updates.clone();
            move |_| updates.set(updates.get() + 1)
        });
        assert_eq!(updates.get(), 1);

        unrelated.update(1u32);
        scope.tick(&mut Context::from_waker(Waker::noop()));
        assert_eq!(updates.get(), 1);

        selected.update(Some(second));
        scope.tick(&mut Context::from_waker(Waker::noop()));
        assert_eq!(updates.get(), 2);

        selected.update(None);
        scope.tick(&mut Context::from_waker(Waker::noop()));
        assert_eq!(updates.get(), 3);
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

/// A full-color desktop window icon in straight-alpha RGBA order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowIcon {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) pixels: Rc<[u8]>,
}

impl WindowIcon {
    /// Returns None for zero dimensions or a buffer of the wrong length.
    pub fn rgba(width: u32, height: u32, pixels: impl Into<Rc<[u8]>>) -> Option<Self> {
        let pixels = pixels.into();
        valid_rgba(width, height, &pixels).then_some(Self {
            width,
            height,
            pixels,
        })
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }
}

impl Signal for WindowIcon {
    type Value = Self;

    fn read(&self) -> Self {
        self.clone()
    }
}

pub(crate) fn valid_rgba(width: u32, height: u32, pixels: &[u8]) -> bool {
    width != 0
        && height != 0
        && (width as usize)
            .checked_mul(height as usize)
            .and_then(|n| n.checked_mul(4))
            == Some(pixels.len())
}

#[derive(Default)]
#[allow(dead_code)] // Mobile windows are sized and activated by the OS.
pub(crate) struct DesktopWindowProps {
    pub min_size: Option<Box<dyn Signal<Value = ContentBounds>>>,
    pub icon: Option<Box<dyn Signal<Value = Option<WindowIcon>>>>,
    pub focus: Option<FocusHandle>,
}

#[cfg(any(
    test,
    feature = "test-utils",
    feature = "appkit",
    feature = "gtk",
    feature = "winui"
))]
impl DesktopWindowProps {
    pub fn bind_focus(
        &mut self,
        ctx: &kale_core::SetupContext,
        present: impl Fn() + 'static,
    ) -> Option<Rc<dyn Fn(bool)>> {
        let report = self.focus.take()?.bind(ctx, move |requested| {
            if requested {
                present();
            }
        })?;
        Some(Rc::new(report))
    }

    pub fn bind_min_size(
        &mut self,
        ctx: &kale_core::SetupContext,
        apply: impl Fn(ContentBounds) + 'static,
    ) {
        if let Some(size) = self.min_size.take() {
            ctx.create_effect(move |_, previous| {
                let size = size.read();
                let next = ContentBounds::sanitized(size.width, size.height);
                if previous != Some(next) {
                    apply(next);
                }
                next
            });
        }
    }

    #[cfg(any(
        test,
        feature = "test-utils",
        all(feature = "gtk", target_os = "linux"),
        feature = "winui"
    ))]
    pub fn bind_icon(
        &mut self,
        ctx: &kale_core::SetupContext,
        apply: impl Fn(Option<WindowIcon>) + 'static,
    ) {
        if let Some(icon) = self.icon.take() {
            ctx.create_effect(move |_, previous| {
                let next = icon.read();
                if previous.as_ref() != Some(&next) {
                    apply(next.clone());
                }
                next
            });
        }
    }
}

pub struct CommonWindow<N> {
    pub(crate) desktop: DesktopWindowProps,
    #[allow(dead_code)] // Unused in builds without a backend.
    pub(crate) on_input: Option<InputHandler>,
    pub(crate) title: Box<dyn Signal<Value = String>>,
    pub(crate) child: BoxedComponent,
    pub(crate) phantom_data: PhantomData<N>,
    #[cfg_attr(not(any(target_os = "android", target_os = "ios")), allow(dead_code))]
    pub(crate) edge_to_edge: bool,
    #[cfg_attr(any(target_os = "android", target_os = "ios"), allow(dead_code))]
    pub(crate) initial_size: (f32, f32),
    #[cfg_attr(any(target_os = "android", target_os = "ios"), allow(dead_code))]
    pub(crate) on_close_request: Option<Rc<dyn Fn() -> bool>>,
    #[allow(dead_code)] // Unused in builds without a backend.
    pub(crate) color_scheme_override: Option<Box<dyn Signal<Value = Option<ColorScheme>>>>,
}

pub trait Window: Component + Sized + 'static {
    /// Creates a window with a reactive title and a single root child.
    ///
    /// Width and height request an initial desktop size in logical pixels.
    /// Android uses the activity's bounds and iOS fills the scene. Both ignore
    /// these dimensions. Use [`HostedWindow::hosted`] there and read
    /// [`CONTENT_BOUNDS`] inside the child for layout.
    fn new(
        title: impl Signal<Value = String> + 'static,
        child: impl Component + 'static,
        width: f32,
        height: f32,
    ) -> Self;

    /// Minimum desktop content size in logical pixels. Zero leaves that axis
    /// to the native minimum. Ignored on mobile.
    #[deprecated(
        since = "0.7.0",
        note = "use DesktopWindow::with_min_size on supported backends. Planned for removal in 0.8.0."
    )]
    fn min_size(self, width: f32, height: f32) -> Self {
        #[allow(deprecated)]
        self.min_size_signal(move || ContentBounds::new(width, height))
    }

    /// Updates the desktop minimum as the layout changes. Negative and
    /// non-finite dimensions are treated as zero. Ignored on mobile.
    #[deprecated(
        since = "0.7.0",
        note = "use DesktopWindow::with_min_size_signal on supported backends. Planned for removal in 0.8.0."
    )]
    fn min_size_signal(self, size: impl Signal<Value = ContentBounds> + 'static) -> Self;

    /// Sets the per-window icon on Windows and X11. None restores the default.
    /// Wayland and macOS use application-level icons. Ignored on mobile.
    #[deprecated(
        since = "0.7.0",
        note = "use WindowIconSupport::with_icon on supported backends. Planned for removal in 0.8.0."
    )]
    fn icon(self, icon: impl Signal<Value = Option<WindowIcon>> + 'static) -> Self;

    /// Requests desktop window activation and observes actual native focus.
    /// The window manager may decline activation. Blur is ignored for windows.
    /// Use a separate handle for keyboard focus within the window.
    /// Android and iOS leave the window handle unbound.
    #[deprecated(
        since = "0.7.0",
        note = "use DesktopWindow::with_focus_handle on supported backends. Planned for removal in 0.8.0."
    )]
    fn focus_handle(self, focus: FocusHandle) -> Self;

    /// Allows the window's direct content to extend under the system bars
    /// on Android and iOS. Desktop windows ignore this setting.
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
    #[deprecated(
        since = "0.7.0",
        note = "use DesktopWindow::with_close_request on supported backends. Planned for removal in 0.8.0."
    )]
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

/// A window whose viewport is supplied by a native host.
///
/// Android uses the activity and iOS fills the scene. The mock uses the
/// harness viewport, initially [`ContentBounds::ZERO`] unless supplied by
/// the host. Read [`CONTENT_BOUNDS`] inside the child to follow rotation and
/// resizing. The host controls dismissal.
pub trait HostedWindow: Window {
    fn hosted(
        title: impl Signal<Value = String> + 'static,
        child: impl Component + 'static,
    ) -> Self {
        Self::new(title, child, 0.0, 0.0)
    }
}

/// Window controls on AppKit, GTK, WinUI and the mock.
///
/// Use [`Window::new`] for the initial size. For generic callers, add
/// `P::Window: DesktopWindow` to the bounds on a `P: Platform` function.
/// The deprecated [`Window`] methods remain available during migration.
pub trait DesktopWindow: Window {
    /// Minimum content size in logical pixels. Zero leaves an axis to the
    /// native minimum.
    fn with_min_size(self, width: f32, height: f32) -> Self {
        self.with_min_size_signal(move || ContentBounds::new(width, height))
    }

    /// Updates the minimum as the signal changes. Negative and non-finite
    /// dimensions are treated as zero.
    fn with_min_size_signal(self, size: impl Signal<Value = ContentBounds> + 'static) -> Self {
        #[allow(deprecated)]
        self.min_size_signal(size)
    }

    /// Requests activation through [`FocusHandle::request_focus`]. The OS may
    /// decline. [`FocusHandle::is_focused`] reports actual native activation
    /// and resets on disposal. Blur is ignored. Use a separate handle for
    /// keyboard focus within the window.
    fn with_focus_handle(self, focus: FocusHandle) -> Self {
        #[allow(deprecated)]
        self.focus_handle(focus)
    }

    /// Intercepts a user close request. Return `true` to allow it or `false`
    /// to keep the window open. App-driven disposal bypasses this callback.
    fn with_close_request(self, handler: impl Fn() -> bool + 'static) -> Self {
        #[allow(deprecated)]
        self.on_close_request(handler)
    }
}

/// Per-window icons on WinUI, Linux GTK with X11, and the mock.
/// On Wayland and macOS, supply an application icon through packaging.
pub trait WindowIconSupport: DesktopWindow {
    /// Checks the current display. On Linux, call on the UI thread after
    /// GTK initialization. Returns false without an X11 display.
    fn supports_window_icon() -> bool;

    /// Binds the RGBA icon. `None` restores the default. On a non-X11
    /// Linux display the binding has no visible effect.
    fn with_icon(self, icon: impl Signal<Value = Option<WindowIcon>> + 'static) -> Self {
        #[allow(deprecated)]
        self.icon(icon)
    }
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
            desktop: Default::default(),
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

    fn min_size_signal(mut self, size: impl Signal<Value = ContentBounds> + 'static) -> Self {
        self.desktop.min_size = Some(Box::new(size));
        self
    }

    fn icon(mut self, icon: impl Signal<Value = Option<WindowIcon>> + 'static) -> Self {
        self.desktop.icon = Some(Box::new(icon));
        self
    }

    fn focus_handle(mut self, focus: FocusHandle) -> Self {
        self.desktop.focus = Some(focus);
        self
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
