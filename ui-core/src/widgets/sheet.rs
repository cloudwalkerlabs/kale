use super::Platform;
use reactive_core::{BoxedComponent, Component, SetupContext, StoredSignal};
use std::marker::PhantomData;

/// Configuration for a [`Sheet`] presentation.
///
/// Backends apply the options supported by their native sheet host:
/// - Android (`BottomSheetDialog`) honors `peek_height`, `start_expanded`, and
///   `draggable`.
/// - UIKit, AppKit, GTK, and WinUI use their native modal sheet presentation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SheetOptions {
    /// Optional collapsed peek height in logical pixels.
    ///
    /// When `None`, the sheet opens fully expanded to its natural (or
    /// viewport-capped) height and skips the collapsed state when dragged.
    /// When `Some(h)`, the sheet supports a collapsed peek detent of `h`
    /// logical pixels and opens collapsed unless `start_expanded` is set.
    pub peek_height: Option<f32>,
    /// Whether the sheet opens in the expanded state.
    ///
    /// Defaults to `true` when `peek_height` is `None`, and `false` when
    /// `peek_height` is `Some(_)`. Ignored when `draggable` is `false` — a
    /// non-draggable sheet always opens expanded so content below the peek
    /// height stays reachable.
    pub start_expanded: Option<bool>,
    /// Whether the user can drag the sheet to expand or dismiss it.
    /// Defaults to `true`. When `false`, the sheet always opens expanded
    /// (overriding `start_expanded(false)`).
    pub draggable: bool,
}

impl Default for SheetOptions {
    fn default() -> Self {
        Self {
            peek_height: None,
            start_expanded: None,
            draggable: true,
        }
    }
}

impl SheetOptions {
    /// Returns whether the sheet should open in the expanded state.
    ///
    /// When `draggable` is `false`, a touch user cannot drag the sheet up from
    /// a collapsed peek state, so it always starts expanded to keep content
    /// reachable.
    pub fn should_start_expanded(&self) -> bool {
        if !self.draggable {
            return true;
        }
        self.start_expanded.unwrap_or(self.peek_height.is_none())
    }
}

/// A native modal sheet controlled by an app-owned boolean signal.
///
/// Setting `open` to `true` mounts `content` in a child component scope and
/// presents it in a native sheet; user dismissal writes `false` back to `open`
/// and disposes the child scope.
pub struct Sheet<P> {
    pub(crate) open: StoredSignal<bool>,
    pub(crate) content: Box<dyn Fn(&mut SetupContext) -> BoxedComponent>,
    pub(crate) options: SheetOptions,
    platform: PhantomData<P>,
}

impl<P> Sheet<P> {
    pub fn new<C: Component + 'static>(
        open: StoredSignal<bool>,
        content: impl Fn(&mut SetupContext) -> C + 'static,
    ) -> Self {
        Self {
            open,
            content: Box::new(move |ctx| Box::new(content(ctx))),
            options: SheetOptions::default(),
            platform: PhantomData,
        }
    }

    /// Sets a collapsed peek height (in logical pixels) for bottom-sheet hosts.
    pub fn peek_height(mut self, height: f32) -> Self {
        self.options.peek_height = Some(height.max(0.0));
        self
    }

    /// Controls whether the sheet opens expanded (`true`) or collapsed at its
    /// peek height (`false`).
    ///
    /// When [`draggable(false)`](Self::draggable) is set, the sheet always
    /// opens expanded regardless of this setting so content below the peek
    /// height remains reachable.
    pub fn start_expanded(mut self, expanded: bool) -> Self {
        self.options.start_expanded = Some(expanded);
        self
    }

    /// Controls whether the user can drag the sheet to resize or dismiss it.
    ///
    /// Setting `draggable(false)` forces the sheet to open expanded (overriding
    /// [`start_expanded(false)`](Self::start_expanded)) so touch users are not
    /// trapped in a collapsed peek state.
    pub fn draggable(mut self, draggable: bool) -> Self {
        self.options.draggable = draggable;
        self
    }

    /// Returns the sheet's presentation options.
    pub fn options(&self) -> SheetOptions {
        self.options
    }
}

/// Native host implementation for [`Sheet`].
pub trait SheetPlatform: Platform {
    fn mount_sheet(ctx: &mut SetupContext, sheet: Sheet<Self>)
    where
        Self: Sized;
}

impl<P: SheetPlatform> Component for Sheet<P> {
    fn setup(self: Box<Self>, ctx: &mut SetupContext) {
        P::mount_sheet(ctx, *self);
    }
}

/// Shared reactive presentation lifecycle for [`Sheet`].
///
/// `present` receives the mounted root view and a `dismiss_from_native` callback
/// that the backend must invoke when the user dismisses the sheet natively.
/// `present` returns a handle whose drop (or explicit `dismiss` callback) closes
/// the native sheet if it is still open.
#[cfg(any(
    test,
    feature = "android",
    feature = "appkit",
    feature = "gtk",
    feature = "uikit",
    feature = "winui",
    feature = "test-utils"
))]
pub(crate) fn bind_sheet<P: Platform, H: 'static>(
    ctx: &SetupContext,
    sheet: Sheet<P>,
    mut present: impl FnMut(P::NativeViewHandle, std::rc::Rc<dyn Fn()>) -> H + 'static,
    dismiss: impl FnMut(H) + 'static,
) {
    use super::HostedView;
    use super::hosted_view::sheet_content;
    use reactive_core::Signal;
    use std::cell::RefCell;
    use std::rc::Rc;

    struct ActiveSheet<V: 'static, H: 'static> {
        host: HostedView<V>,
        handle: H,
    }

    let parent = ctx.component_id();
    let open = sheet.open;
    let content = sheet.content;
    let active: Rc<RefCell<Option<ActiveSheet<P::NativeViewHandle, H>>>> =
        Rc::new(RefCell::new(None));
    let dismiss = Rc::new(RefCell::new(dismiss));

    {
        let active = active.clone();
        let dismiss = dismiss.clone();
        ctx.on_cleanup(move || {
            if let Some(sheet) = active.borrow_mut().take() {
                (dismiss.borrow_mut())(sheet.handle);
                drop(sheet.host);
            }
        });
    }

    ctx.create_effect(move |scope, _| {
        let should_open = open.read();
        let is_open = active.borrow().is_some();
        if should_open && !is_open {
            let host = HostedView::new(scope, parent, P::native_view_registry_key(), |ctx| {
                let child = content(ctx);
                ctx.boxed_child(sheet_content::<P>(child));
            });
            let view = host.view().expect("sheet Flex must register a root view");
            let open_on_dismiss = open.clone();
            let active_on_dismiss = active.clone();
            let on_native_dismiss: Rc<dyn Fn()> = Rc::new(move || {
                // Drop the hosted subtree and handle without calling native dismiss again.
                let _ = active_on_dismiss.borrow_mut().take();
                open_on_dismiss.update_if_changes(false);
            });
            let handle = present(view, on_native_dismiss);
            *active.borrow_mut() = Some(ActiveSheet { host, handle });
        } else if !should_open && is_open {
            if let Some(sheet) = active.borrow_mut().take() {
                (dismiss.borrow_mut())(sheet.handle);
                drop(sheet.host);
            }
        }
    });
}
