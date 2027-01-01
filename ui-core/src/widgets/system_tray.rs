//! Declarative, fine-grained reactive desktop system tray (status bar icon).
//!
//! [`SystemTray`] is a desktop-only logical [`Component`] (like
//! [`MenuBar`](super::MenuBar)) that mounts directly into the native desktop
//! tray / status bar:
//!
//! - **macOS (AppKit)**: `NSStatusBar::systemStatusBar()` + `NSStatusItem` +
//!   `NSStatusBarButton` + `NSMenu`, with reactive [`DockVisibility`] mapped to
//!   `NSApplicationActivationPolicy`.
//! - **Linux (GTK 4)**: Zero-dependency `org.kde.StatusNotifierItem` +
//!   `com.canonical.dbusmenu` exported over `gtk4::gio::DBusConnection` on the
//!   GLib main loop (X11 & Wayland).
//! - **Windows (WinUI 3)**: `Shell_NotifyIconW` (`NOTIFYICON_VERSION_4`) on a
//!   dedicated hidden top-level Win32 window with native `TrackPopupMenuEx`.
//!
//! By default, mounting a `SystemTray` keeps the desktop application alive when
//! all [`Window`](super::Window)s are closed (`keep_alive = true`). Call
//! `.keep_alive(false)` to opt out, or invoke `kale::desktop::quit()` (or
//! `StandardMenuItem::Quit`) to terminate the application explicitly.

#![cfg_attr(
    not(any(
        test,
        feature = "appkit",
        feature = "gtk",
        feature = "winui",
        feature = "test-utils"
    )),
    allow(dead_code)
)]

use super::menu_bar::MenuEntry;
use super::{MenuBuilder, Platform, StandardMenuItem, VectorAsset};
use kale_core::{Component, SetupContext, Signal};
use std::marker::PhantomData;
use std::rc::Rc;

/// Icon rendered in the desktop system tray / status bar.
#[derive(Clone, Debug, PartialEq)]
pub enum TrayIcon {
    /// Monochrome template vector icon that adapts automatically to the system
    /// panel or taskbar light/dark theme (`NSImage::setTemplate(true)` on
    /// macOS; tinted to the panel/taskbar foreground on Windows and Linux).
    Template(VectorAsset),
    /// Full-color vector icon rendered with its own palette (still choosing
    /// `light_bytes` / `dark_bytes` when both are provided).
    Vector(VectorAsset),
    /// Straight-alpha RGBA32 pixel buffer (`pixels.len() == width * height * 4`).
    Rgba {
        width: u32,
        height: u32,
        pixels: Rc<[u8]>,
    },
    /// No icon (for title-only status items, such as a macOS menu bar timer).
    None,
}

impl TrayIcon {
    /// Creates a monochrome template icon that adapts to light/dark system bars.
    pub const fn template(asset: VectorAsset) -> Self {
        Self::Template(asset)
    }

    /// Creates a full-color vector tray icon.
    pub const fn vector(asset: VectorAsset) -> Self {
        Self::Vector(asset)
    }

    /// Creates a tray icon from straight-alpha RGBA32 pixels.
    ///
    /// Returns [`TrayIcon::None`] if `width == 0`, `height == 0`, or
    /// `pixels.len() != (width as usize) * (height as usize) * 4`.
    pub fn rgba(width: u32, height: u32, pixels: impl Into<Rc<[u8]>>) -> Self {
        let pixels = pixels.into();
        if !super::valid_rgba(width, height, &pixels) {
            return Self::None;
        }
        Self::Rgba {
            width,
            height,
            pixels,
        }
    }

    /// Creates an empty icon (title-only status item).
    pub const fn none() -> Self {
        Self::None
    }
}

impl Signal for TrayIcon {
    type Value = Self;

    fn read(&self) -> Self {
        self.clone()
    }
}

/// Scroll direction reported by [`TrayEvent::Scroll`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TrayScrollOrientation {
    Horizontal,
    Vertical,
}

/// Native interaction event fired by a [`SystemTray`] item.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TrayEvent {
    /// Primary activation (left-click on macOS/Windows, `Activate` on Linux
    /// SNI, or keyboard Space/Enter activation on Windows).
    Click,
    /// Double primary click (Windows `WM_LBUTTONDBLCLK`, macOS `clickCount >= 2`
    /// when custom click handling is active).
    DoubleClick,
    /// Secondary/right click (macOS right-click, Windows `WM_CONTEXTMENU` /
    /// `WM_RBUTTONUP`, Linux SNI `ContextMenu`).
    SecondaryClick,
    /// Middle mouse click (macOS `OtherMouseUp`, Windows `WM_MBUTTONUP`,
    /// Linux SNI `SecondaryActivate`).
    MiddleClick,
    /// Mouse wheel or trackpad scroll over the tray icon (Linux SNI `Scroll`,
    /// macOS `NSScrollWheel` on the status bar button).
    Scroll {
        delta: i32,
        orientation: TrayScrollOrientation,
    },
    /// Fired just before the attached native tray menu opens.
    MenuOpening,
    /// Fired after the attached native tray menu closes.
    MenuClosed,
}

/// Controls Dock / application-switcher visibility on macOS.
///
/// Ignored on Linux and Windows, where taskbar entries are per-window.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum DockVisibility {
    /// Always appear in the macOS Dock (`NSApplicationActivationPolicy::Regular`).
    #[default]
    Always,
    /// Show in the macOS Dock while at least one [`Window`](super::Window) is
    /// open, and switch to `NSApplicationActivationPolicy::Accessory` when all
    /// windows are closed so the app stays resident solely in the menu bar.
    WhenWindowOpen,
    /// Never appear in the macOS Dock (`NSApplicationActivationPolicy::Accessory`).
    Never,
}

impl Signal for DockVisibility {
    type Value = Self;

    fn read(&self) -> Self {
        *self
    }
}

/// Event callbacks attached to a [`SystemTray`].
#[derive(Clone, Default)]
pub(crate) struct TrayEventHandlers {
    pub(crate) on_event: Option<Rc<dyn Fn(TrayEvent)>>,
    pub(crate) on_click: Option<Rc<dyn Fn()>>,
    pub(crate) on_double_click: Option<Rc<dyn Fn()>>,
    pub(crate) on_secondary_click: Option<Rc<dyn Fn()>>,
    pub(crate) on_middle_click: Option<Rc<dyn Fn()>>,
    pub(crate) on_scroll: Option<Rc<dyn Fn(i32, TrayScrollOrientation)>>,
    pub(crate) on_menu_open: Option<Rc<dyn Fn()>>,
    pub(crate) on_menu_close: Option<Rc<dyn Fn()>>,
}

impl TrayEventHandlers {
    /// Dispatches `event` to its dedicated convenience handler (if any) and to
    /// the unified `on_event` handler (if any).
    #[cfg_attr(
        not(any(
            test,
            feature = "appkit",
            feature = "gtk",
            feature = "winui",
            feature = "test-utils"
        )),
        allow(dead_code)
    )]
    pub(crate) fn dispatch(&self, event: TrayEvent) {
        match event {
            TrayEvent::Click => {
                if let Some(cb) = &self.on_click {
                    cb();
                }
            }
            TrayEvent::DoubleClick => {
                if let Some(cb) = &self.on_double_click {
                    cb();
                }
            }
            TrayEvent::SecondaryClick => {
                if let Some(cb) = &self.on_secondary_click {
                    cb();
                }
            }
            TrayEvent::MiddleClick => {
                if let Some(cb) = &self.on_middle_click {
                    cb();
                }
            }
            TrayEvent::Scroll { delta, orientation } => {
                if let Some(cb) = &self.on_scroll {
                    cb(delta, orientation);
                }
            }
            TrayEvent::MenuOpening => {
                if let Some(cb) = &self.on_menu_open {
                    cb();
                }
            }
            TrayEvent::MenuClosed => {
                if let Some(cb) = &self.on_menu_close {
                    cb();
                }
            }
        }
        if let Some(cb) = &self.on_event {
            cb(event);
        }
    }

    #[cfg_attr(
        not(any(
            test,
            feature = "appkit",
            feature = "gtk",
            feature = "winui",
            feature = "test-utils"
        )),
        allow(dead_code)
    )]
    pub(crate) fn has_primary_action(&self) -> bool {
        self.on_click.is_some() || self.on_double_click.is_some()
    }

    #[cfg_attr(not(feature = "appkit"), allow(dead_code))]
    pub(crate) fn has_custom_interaction(&self) -> bool {
        self.on_event.is_some()
            || self.on_click.is_some()
            || self.on_double_click.is_some()
            || self.on_secondary_click.is_some()
            || self.on_middle_click.is_some()
            || self.on_scroll.is_some()
    }
}

/// Shared, backend-consumable specification of a [`SystemTray`].
#[derive(Clone)]
pub(crate) struct SystemTraySpec {
    pub(crate) id: Option<String>,
    pub(crate) icon: Rc<dyn Signal<Value = TrayIcon>>,
    pub(crate) title: Option<Rc<dyn Signal<Value = String>>>,
    pub(crate) tooltip: Option<Rc<dyn Signal<Value = String>>>,
    pub(crate) visible: Rc<dyn Signal<Value = bool>>,
    pub(crate) keep_alive: bool,
    pub(crate) dock_visibility: Rc<dyn Signal<Value = DockVisibility>>,
    pub(crate) menu_entries: Option<Vec<MenuEntry>>,
    pub(crate) menu_on_left_click: Option<bool>,
    pub(crate) handlers: TrayEventHandlers,
}

impl SystemTraySpec {
    /// Returns whether a primary (left) click should open the attached menu on
    /// backends that support both single- and double-click tray actions
    /// (AppKit, WinUI, and `MockPlatform`).
    ///
    /// Defaults to `true` when a menu is attached and neither `on_click` nor
    /// `on_double_click` was registered, or `false` when a primary click
    /// handler is present. Can be overridden explicitly via
    /// [`SystemTray::menu_on_left_click`].
    #[cfg_attr(
        not(any(test, feature = "appkit", feature = "winui", feature = "test-utils")),
        allow(dead_code)
    )]
    pub(crate) fn opens_menu_on_left_click(&self) -> bool {
        self.opens_menu_on_left_click_with_double_click(true)
    }

    /// Returns whether a primary (left) click should open the attached menu,
    /// treating `on_double_click` as a primary action only when
    /// `supports_double_click` is `true`.
    #[cfg_attr(
        not(any(
            test,
            feature = "appkit",
            feature = "gtk",
            feature = "winui",
            feature = "test-utils"
        )),
        allow(dead_code)
    )]
    pub(crate) fn opens_menu_on_left_click_with_double_click(
        &self,
        supports_double_click: bool,
    ) -> bool {
        if self.menu_entries.is_none() {
            return false;
        }
        let has_primary = if supports_double_click {
            self.handlers.has_primary_action()
        } else {
            self.handlers.on_click.is_some()
        };
        self.menu_on_left_click.unwrap_or(!has_primary)
    }
}

/// Declarative desktop system tray (status bar icon) component.
///
/// Mount at the application root (or conditionally inside `Show` / `Switch` /
/// `Match`). Disposing the component removes the native tray icon and releases
/// its keep-alive hold.
pub struct SystemTray<P> {
    pub(crate) spec: SystemTraySpec,
    platform: PhantomData<fn() -> P>,
}

impl<P> SystemTray<P> {
    /// Declares a desktop system tray item driven by `icon`.
    pub fn new(icon: impl Signal<Value = TrayIcon> + 'static) -> Self {
        Self {
            spec: SystemTraySpec {
                id: None,
                icon: Rc::new(icon),
                title: None,
                tooltip: None,
                visible: Rc::new(true),
                keep_alive: true,
                dock_visibility: Rc::new(DockVisibility::Always),
                menu_entries: None,
                menu_on_left_click: None,
                handlers: TrayEventHandlers::default(),
            },
            platform: PhantomData,
        }
    }

    /// Sets an optional stable identifier used by the OS to persist tray icon
    /// placement (`NSStatusItem.autosaveName` on macOS, SNI `Id` on Linux,
    /// stable notification icon ID on Windows).
    pub fn id(mut self, id: impl Into<String>) -> Self {
        self.spec.id = Some(id.into());
        self
    }

    /// Sets a reactive text label displayed next to the tray icon on platforms
    /// that support status bar text (macOS menu bar and Linux panels supporting
    /// `XAyatanaLabel`). No-op on Windows.
    pub fn title(mut self, title: impl Signal<Value = String> + 'static) -> Self {
        self.spec.title = Some(Rc::new(title));
        self
    }

    /// Sets reactive hover tooltip text for the tray icon.
    pub fn tooltip(mut self, tooltip: impl Signal<Value = String> + 'static) -> Self {
        self.spec.tooltip = Some(Rc::new(tooltip));
        self
    }

    /// Reactively shows or hides the tray icon while preserving its OS slot.
    pub fn visible(mut self, visible: impl Signal<Value = bool> + 'static) -> Self {
        self.spec.visible = Rc::new(visible);
        self
    }

    /// Controls whether mounting this tray icon keeps the desktop application
    /// running after all windows are closed. Defaults to `true`.
    pub fn keep_alive(mut self, keep_alive: bool) -> Self {
        self.spec.keep_alive = keep_alive;
        self
    }

    /// Reactively controls macOS Dock visibility (`NSApplicationActivationPolicy`).
    /// Ignored on Linux and Windows.
    pub fn dock_visibility(
        mut self,
        visibility: impl Signal<Value = DockVisibility> + 'static,
    ) -> Self {
        self.spec.dock_visibility = Rc::new(visibility);
        self
    }

    /// Attaches a declarative native menu built with [`MenuBuilder`] (reusing
    /// the same items, checkboxes, radio groups, submenus, separators, `.when`,
    /// and `.dynamic` sections as [`MenuBar`](super::MenuBar)).
    ///
    /// Tray menus keep `StandardMenuItem::Quit` on all desktops and
    /// `StandardMenuItem::About` on AppKit. Other standard items are
    /// filtered out. Use `MenuBuilder::item` for app-defined commands.
    pub fn menu(mut self, build: impl FnOnce(&mut MenuBuilder)) -> Self {
        let mut builder = MenuBuilder::new();
        build(&mut builder);
        self.spec.menu_entries = Some(builder.into_entries());
        self
    }

    /// Explicitly overrides whether primary (left) click opens the attached
    /// menu.
    ///
    /// By default, automatic left-click menu opening is enabled whenever a
    /// menu is attached and no primary click handler supported by the backend
    /// is registered:
    ///
    /// - **AppKit and WinUI**: registering `on_click` or `on_double_click`
    ///   disables automatic menu opening by default.
    /// - **GTK**: only `on_click` disables automatic menu opening by default.
    ///   Because GTK has no tray double-click event, registering
    ///   `on_double_click` alone leaves automatic menu opening enabled
    ///   (`ItemIsMenu = true`) unless overridden with
    ///   `.menu_on_left_click(false)`.
    ///
    /// Without an attached menu, left-click menu opening is always disabled
    /// regardless of this override. GTK advertises this preference through
    /// `ItemIsMenu`; the panel decides how to handle activation.
    pub fn menu_on_left_click(mut self, enabled: bool) -> Self {
        self.spec.menu_on_left_click = Some(enabled);
        self
    }

    /// Registers a unified handler receiving every [`TrayEvent`] emitted by
    /// this tray icon.
    pub fn on_event(mut self, handler: impl Fn(TrayEvent) + 'static) -> Self {
        self.spec.handlers.on_event = Some(Rc::new(handler));
        self
    }

    /// Handles primary click / activation (`TrayEvent::Click`).
    pub fn on_click(mut self, handler: impl Fn() + 'static) -> Self {
        self.spec.handlers.on_click = Some(Rc::new(handler));
        self
    }

    /// Handles double primary click (`TrayEvent::DoubleClick`) on AppKit
    /// and WinUI.
    ///
    /// GTK has no double-click event for tray items, so registering
    /// `on_double_click` alone does not disable GTK's default left-click menu
    /// (`ItemIsMenu = true`).
    pub fn on_double_click(mut self, handler: impl Fn() + 'static) -> Self {
        self.spec.handlers.on_double_click = Some(Rc::new(handler));
        self
    }

    /// Handles secondary / right click (`TrayEvent::SecondaryClick`).
    pub fn on_secondary_click(mut self, handler: impl Fn() + 'static) -> Self {
        self.spec.handlers.on_secondary_click = Some(Rc::new(handler));
        self
    }

    /// Handles middle click (`TrayEvent::MiddleClick`, Linux `SecondaryActivate`).
    pub fn on_middle_click(mut self, handler: impl Fn() + 'static) -> Self {
        self.spec.handlers.on_middle_click = Some(Rc::new(handler));
        self
    }

    /// Handles scroll wheel / trackpad scroll over the tray icon
    /// (`TrayEvent::Scroll`) on AppKit and GTK. WinUI has no tray scroll event.
    pub fn on_scroll(mut self, handler: impl Fn(i32, TrayScrollOrientation) + 'static) -> Self {
        self.spec.handlers.on_scroll = Some(Rc::new(handler));
        self
    }

    /// Fired just before the attached tray menu opens (`TrayEvent::MenuOpening`).
    pub fn on_menu_open(mut self, handler: impl Fn() + 'static) -> Self {
        self.spec.handlers.on_menu_open = Some(Rc::new(handler));
        self
    }

    /// Fired after the attached tray menu closes (`TrayEvent::MenuClosed`).
    pub fn on_menu_close(mut self, handler: impl Fn() + 'static) -> Self {
        self.spec.handlers.on_menu_close = Some(Rc::new(handler));
        self
    }

    #[cfg_attr(
        not(any(
            test,
            feature = "appkit",
            feature = "gtk",
            feature = "winui",
            feature = "test-utils"
        )),
        allow(dead_code)
    )]
    pub(crate) fn into_spec(self) -> SystemTraySpec {
        self.spec
    }
}

/// Native host implementation for [`SystemTray`] and desktop application exit.
///
/// Implemented only by desktop backends (`AppKit`, `Gtk`, `WinUI`) and
/// `MockPlatform` — not by mobile backends (`UIKit`, `Android`).
pub trait SystemTrayPlatform: Platform {
    fn mount_system_tray(ctx: &mut SetupContext, tray: SystemTray<Self>)
    where
        Self: Sized;

    /// Cleanly terminates the desktop application event loop.
    fn quit_app();
}

impl<P: SystemTrayPlatform> Component for SystemTray<P> {
    fn setup(self: Box<Self>, ctx: &mut SetupContext) {
        P::mount_system_tray(ctx, *self);
    }
}

/// Whether a [`StandardMenuItem`] is meaningful in a detached tray menu
/// (which has no active document or focused window).
#[cfg_attr(
    not(any(
        test,
        feature = "appkit",
        feature = "gtk",
        feature = "winui",
        feature = "test-utils"
    )),
    allow(dead_code)
)]
pub(crate) const fn is_supported_tray_standard_item(
    kind: StandardMenuItem,
    is_macos: bool,
) -> bool {
    match kind {
        StandardMenuItem::Quit => true,
        StandardMenuItem::About => is_macos,
        StandardMenuItem::Undo
        | StandardMenuItem::Redo
        | StandardMenuItem::Cut
        | StandardMenuItem::Copy
        | StandardMenuItem::Paste
        | StandardMenuItem::SelectAll
        | StandardMenuItem::CloseWindow
        | StandardMenuItem::Minimize
        | StandardMenuItem::Zoom
        | StandardMenuItem::ToggleFullscreen
        | StandardMenuItem::Preferences
        | StandardMenuItem::Hide
        | StandardMenuItem::HideOthers
        | StandardMenuItem::ShowAll
        | StandardMenuItem::Services => false,
    }
}

/// Filters unsupported window-bound [`StandardMenuItem`]s from tray menu
/// entries and collapses leading, trailing, and consecutive separators.
#[cfg_attr(
    not(any(
        test,
        feature = "appkit",
        feature = "gtk",
        feature = "winui",
        feature = "test-utils"
    )),
    allow(dead_code)
)]
pub(crate) fn normalize_tray_entries(entries: Vec<MenuEntry>, is_macos: bool) -> Vec<MenuEntry> {
    let mut out = Vec::with_capacity(entries.len());
    for entry in entries {
        match entry {
            MenuEntry::Standard(std_item)
                if !is_supported_tray_standard_item(std_item.kind, is_macos) =>
            {
                continue;
            }
            MenuEntry::Separator => {
                if out.is_empty() || matches!(out.last(), Some(MenuEntry::Separator)) {
                    continue;
                }
                out.push(MenuEntry::Separator);
            }
            MenuEntry::Submenu(mut submenu) => {
                submenu.entries = normalize_tray_entries(submenu.entries, is_macos);
                out.push(MenuEntry::Submenu(submenu));
            }
            other => out.push(other),
        }
    }
    while matches!(out.last(), Some(MenuEntry::Separator)) {
        out.pop();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[test]
    fn tray_icon_rgba_validates_dimensions_and_length() {
        assert_eq!(TrayIcon::rgba(0, 2, vec![]), TrayIcon::None);
        assert_eq!(TrayIcon::rgba(2, 2, vec![0; 12]), TrayIcon::None);
        assert_eq!(TrayIcon::rgba(1 << 31, 1 << 31, vec![]), TrayIcon::None);
        let valid = TrayIcon::rgba(2, 2, vec![255; 16]);
        assert!(matches!(
            valid,
            TrayIcon::Rgba {
                width: 2,
                height: 2,
                ..
            }
        ));
    }

    #[test]
    fn opens_menu_on_left_click_follows_primary_handler_and_override() {
        let menu_only = SystemTray::<()>::new(TrayIcon::none()).menu(|m| {
            m.item("Open", || {});
        });
        assert!(menu_only.spec.opens_menu_on_left_click());

        let with_click = SystemTray::<()>::new(TrayIcon::none())
            .on_click(|| {})
            .menu(|m| {
                m.item("Open", || {});
            });
        assert!(!with_click.spec.opens_menu_on_left_click());

        let with_double_click = SystemTray::<()>::new(TrayIcon::none())
            .on_double_click(|| {})
            .menu(|m| {
                m.item("Open", || {});
            });
        assert!(!with_double_click.spec.opens_menu_on_left_click());

        let with_event_only = SystemTray::<()>::new(TrayIcon::none())
            .on_event(|_| {})
            .menu(|m| {
                m.item("Open", || {});
            });
        assert!(with_event_only.spec.opens_menu_on_left_click());

        let forced_on = SystemTray::<()>::new(TrayIcon::none())
            .on_click(|| {})
            .menu_on_left_click(true)
            .menu(|m| {
                m.item("Open", || {});
            });
        assert!(forced_on.spec.opens_menu_on_left_click());

        let forced_on_double_click = SystemTray::<()>::new(TrayIcon::none())
            .on_double_click(|| {})
            .menu_on_left_click(true)
            .menu(|m| {
                m.item("Open", || {});
            });
        assert!(forced_on_double_click.spec.opens_menu_on_left_click());

        let forced_off = SystemTray::<()>::new(TrayIcon::none())
            .menu_on_left_click(false)
            .menu(|m| {
                m.item("Open", || {});
            });
        assert!(!forced_off.spec.opens_menu_on_left_click());

        let no_menu = SystemTray::<()>::new(TrayIcon::none()).menu_on_left_click(true);
        assert!(!no_menu.spec.opens_menu_on_left_click());
    }

    #[test]
    fn opens_menu_on_left_click_without_double_click_support() {
        let menu_only = SystemTray::<()>::new(TrayIcon::none()).menu(|m| {
            m.standard(StandardMenuItem::Quit);
        });
        assert!(
            menu_only
                .spec
                .opens_menu_on_left_click_with_double_click(false)
        );

        let double_click_only = SystemTray::<()>::new(TrayIcon::none())
            .menu(|m| {
                m.standard(StandardMenuItem::Quit);
            })
            .on_double_click(|| {});
        assert!(
            double_click_only
                .spec
                .opens_menu_on_left_click_with_double_click(false)
        );

        let single_click = SystemTray::<()>::new(TrayIcon::none())
            .menu(|m| {
                m.standard(StandardMenuItem::Quit);
            })
            .on_click(|| {});
        assert!(
            !single_click
                .spec
                .opens_menu_on_left_click_with_double_click(false)
        );

        let single_and_double = SystemTray::<()>::new(TrayIcon::none())
            .menu(|m| {
                m.standard(StandardMenuItem::Quit);
            })
            .on_click(|| {})
            .on_double_click(|| {});
        assert!(
            !single_and_double
                .spec
                .opens_menu_on_left_click_with_double_click(false)
        );

        let override_true = SystemTray::<()>::new(TrayIcon::none())
            .menu(|m| {
                m.standard(StandardMenuItem::Quit);
            })
            .on_click(|| {})
            .menu_on_left_click(true);
        assert!(
            override_true
                .spec
                .opens_menu_on_left_click_with_double_click(false)
        );

        let override_false_menu_only = SystemTray::<()>::new(TrayIcon::none())
            .menu(|m| {
                m.standard(StandardMenuItem::Quit);
            })
            .menu_on_left_click(false);
        assert!(
            !override_false_menu_only
                .spec
                .opens_menu_on_left_click_with_double_click(false)
        );

        let override_false_double_click = SystemTray::<()>::new(TrayIcon::none())
            .menu(|m| {
                m.standard(StandardMenuItem::Quit);
            })
            .on_double_click(|| {})
            .menu_on_left_click(false);
        assert!(
            !override_false_double_click
                .spec
                .opens_menu_on_left_click_with_double_click(false)
        );

        let no_menu = SystemTray::<()>::new(TrayIcon::none());
        assert!(
            !no_menu
                .spec
                .opens_menu_on_left_click_with_double_click(false)
        );

        let no_menu_override_true =
            SystemTray::<()>::new(TrayIcon::none()).menu_on_left_click(true);
        assert!(
            !no_menu_override_true
                .spec
                .opens_menu_on_left_click_with_double_click(false)
        );
    }

    #[test]
    fn event_handlers_dispatch_dedicated_and_unified_callbacks() {
        let log = Rc::new(RefCell::new(Vec::<String>::new()));
        let l1 = log.clone();
        let l2 = log.clone();
        let l3 = log.clone();
        let tray = SystemTray::<()>::new(TrayIcon::none())
            .on_click(move || l1.borrow_mut().push("click".into()))
            .on_scroll(move |d, o| l2.borrow_mut().push(format!("scroll:{d}:{o:?}")))
            .on_event(move |e| l3.borrow_mut().push(format!("event:{e:?}")));

        tray.spec.handlers.dispatch(TrayEvent::Click);
        tray.spec.handlers.dispatch(TrayEvent::Scroll {
            delta: -120,
            orientation: TrayScrollOrientation::Vertical,
        });
        tray.spec.handlers.dispatch(TrayEvent::MiddleClick);

        assert_eq!(
            *log.borrow(),
            vec![
                "click",
                "event:Click",
                "scroll:-120:Vertical",
                "event:Scroll { delta: -120, orientation: Vertical }",
                "event:MiddleClick",
            ]
        );
    }

    #[test]
    fn normalize_tray_entries_filters_window_standard_items_and_collapses_separators() {
        let mut builder = MenuBuilder::new();
        builder.separator();
        builder.standard(StandardMenuItem::Cut);
        builder.separator();
        builder.item("Open", || {});
        builder.separator();
        builder.standard(StandardMenuItem::About);
        builder.separator();
        builder.standard(StandardMenuItem::Quit);
        builder.separator();

        let non_macos = normalize_tray_entries(builder.into_entries(), false);
        assert_eq!(non_macos.len(), 3); // Open, Separator, Quit
        assert!(matches!(non_macos[0], MenuEntry::Action(_)));
        assert!(matches!(non_macos[1], MenuEntry::Separator));
        assert!(matches!(
            non_macos[2],
            MenuEntry::Standard(ref s) if s.kind == StandardMenuItem::Quit
        ));

        let mut builder = MenuBuilder::new();
        builder.standard(StandardMenuItem::About);
        builder.standard(StandardMenuItem::Quit);
        let macos = normalize_tray_entries(builder.into_entries(), true);
        assert_eq!(macos.len(), 2);
    }
}
