//! Declarative, fine-grained reactive desktop menu bar.
//!
//! [`MenuBar`] is a logical component (like [`Alert`](super::Alert) and
//! [`Sheet`](super::Sheet)) that binds directly to the native desktop menu bar
//! without introducing an intermediate virtual DOM:
//!
//! - Mounted **inside a [`Window`](super::Window)**, it attaches to that window
//!   (on macOS, AppKit activates the window's menu bar whenever that window is
//!   key; on GTK 4 and WinUI 3, the menu bar renders at the top of the window
//!   above its content).
//! - Mounted **at the application root** (outside any `Window`), it registers
//!   the application-wide default menu bar (on macOS, used whenever no key
//!   window overrides it; on GTK 4, exported via `gtk4::Application::set_menubar`;
//!   on WinUI 3, instantiated in each window that does not mount its own
//!   window-scoped `MenuBar`).
//! - Nested `MenuBar` components form a LIFO stack per host, so mounting one
//!   inside `Show` / `Switch` / `Match` cleanly overrides and restores the
//!   previous menu bar on disposal.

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

use super::{Key, KeyModifiers, KeyShortcut, Platform};
use kale_core::{Component, SetupContext, Signal};
use std::marker::PhantomData;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_RADIO_GROUP_ID: AtomicU64 = AtomicU64::new(1);

/// Semantic role of a top-level [`Menu`] in a [`MenuBar`].
///
/// On macOS, `Window` wires into `NSApplication::setWindowsMenu` (automatic
/// open-window list) and `Help` wires into `NSApplication::setHelpMenu`
/// (Spotlight Help search bar). Ignored on Linux and Windows.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum MenuRole {
    #[default]
    Standard,
    Window,
    Help,
}

/// Semantic placement role for a custom menu action item.
///
/// On Linux and Windows, items stay in the menu where they were declared.
/// On macOS, items tagged with [`About`](Self::About),
/// [`Preferences`](Self::Preferences), or [`Quit`](Self::Quit) are relocated
/// into their standard slots in the macOS Application menu.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum MenuActionRole {
    #[default]
    None,
    About,
    Preferences,
    Quit,
}

/// Predefined OS-standard menu items with platform-idiomatic labels, shortcuts,
/// and default native behavior.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum StandardMenuItem {
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    SelectAll,
    CloseWindow,
    Minimize,
    Zoom,
    ToggleFullscreen,
    About,
    /// Disabled Settings entry. Use a custom action with
    /// [`MenuActionRole::Preferences`] to open the application's settings.
    Preferences,
    Quit,
    /// macOS Application menu: Hide `<AppName>` (`⌘H`). Omitted on Linux/Windows.
    Hide,
    /// macOS Application menu: Hide Others (`⌥⌘H`). Omitted on Linux/Windows.
    HideOthers,
    /// macOS Application menu: Show All. Omitted on Linux/Windows.
    ShowAll,
    /// macOS Application menu: Services submenu. Omitted on Linux/Windows.
    Services,
}

impl StandardMenuItem {
    /// Default English title used when no custom title is supplied.
    pub fn default_title(self, app_name: Option<&str>) -> String {
        match self {
            Self::Undo => "Undo".into(),
            Self::Redo => "Redo".into(),
            Self::Cut => "Cut".into(),
            Self::Copy => "Copy".into(),
            Self::Paste => "Paste".into(),
            Self::SelectAll => "Select All".into(),
            Self::CloseWindow => "Close Window".into(),
            Self::Minimize => "Minimize".into(),
            Self::Zoom => "Zoom".into(),
            Self::ToggleFullscreen => "Toggle Full Screen".into(),
            Self::About => match app_name {
                Some(name) if !name.is_empty() => format!("About {name}"),
                _ => "About".into(),
            },
            Self::Preferences => "Settings…".into(),
            Self::Quit => match app_name {
                Some(name) if !name.is_empty() => format!("Quit {name}"),
                _ => "Quit".into(),
            },
            Self::Hide => match app_name {
                Some(name) if !name.is_empty() => format!("Hide {name}"),
                _ => "Hide".into(),
            },
            Self::HideOthers => "Hide Others".into(),
            Self::ShowAll => "Show All".into(),
            Self::Services => "Services".into(),
        }
    }

    /// Default keyboard shortcut for this standard command on the current target.
    pub const fn default_shortcut(self) -> Option<KeyShortcut> {
        match self {
            Self::Undo => Some(KeyShortcut::primary(Key::char('z'))),
            Self::Redo => {
                if cfg!(target_os = "windows") {
                    Some(KeyShortcut::primary(Key::char('y')))
                } else {
                    Some(KeyShortcut::new(
                        Key::char('z'),
                        KeyModifiers::PRIMARY_SHIFT,
                    ))
                }
            }
            Self::Cut => Some(KeyShortcut::primary(Key::char('x'))),
            Self::Copy => Some(KeyShortcut::primary(Key::char('c'))),
            Self::Paste => Some(KeyShortcut::primary(Key::char('v'))),
            Self::SelectAll => Some(KeyShortcut::primary(Key::char('a'))),
            Self::CloseWindow => Some(KeyShortcut::primary(Key::char('w'))),
            Self::Minimize => {
                if cfg!(target_os = "macos") {
                    Some(KeyShortcut::primary(Key::char('m')))
                } else {
                    None
                }
            }
            Self::Zoom => None,
            Self::ToggleFullscreen => {
                if cfg!(target_os = "macos") {
                    // Handled natively with Ctrl+Cmd+F on AppKit.
                    None
                } else {
                    Some(KeyShortcut::plain(Key::F(11)))
                }
            }
            Self::About => None,
            Self::Preferences => Some(KeyShortcut::primary(Key::char(','))),
            Self::Quit => Some(KeyShortcut::primary(Key::char('q'))),
            Self::Hide => {
                if cfg!(target_os = "macos") {
                    Some(KeyShortcut::primary(Key::char('h')))
                } else {
                    None
                }
            }
            Self::HideOthers => {
                if cfg!(target_os = "macos") {
                    Some(KeyShortcut::new(
                        Key::char('h'),
                        KeyModifiers::PRIMARY.with_alt(),
                    ))
                } else {
                    None
                }
            }
            Self::ShowAll | Self::Services => None,
        }
    }

    /// Whether this item only applies to the macOS Application menu.
    pub const fn is_macos_only(self) -> bool {
        matches!(
            self,
            Self::Hide | Self::HideOthers | Self::ShowAll | Self::Services
        )
    }

    /// Corresponding macOS Application menu relocation role, if any.
    pub const fn app_menu_role(self) -> MenuActionRole {
        match self {
            Self::About => MenuActionRole::About,
            Self::Preferences => MenuActionRole::Preferences,
            Self::Quit => MenuActionRole::Quit,
            _ => MenuActionRole::None,
        }
    }
}

/// An action item in a desktop menu.
#[derive(Clone)]
pub struct MenuActionItem {
    pub(crate) title: Rc<dyn Signal<Value = String>>,
    pub(crate) enabled: Rc<dyn Signal<Value = bool>>,
    pub(crate) shortcut: Option<KeyShortcut>,
    pub(crate) role: MenuActionRole,
    pub(crate) on_press: Rc<dyn Fn()>,
}

impl MenuActionItem {
    /// Sets a keyboard shortcut shown alongside the item and wired to native
    /// menu accelerator dispatch.
    pub fn shortcut(&mut self, shortcut: KeyShortcut) -> &mut Self {
        self.shortcut = Some(shortcut);
        self
    }

    /// Reactively enables or disables the item.
    pub fn enabled(&mut self, enabled: impl Signal<Value = bool> + 'static) -> &mut Self {
        self.enabled = Rc::new(enabled);
        self
    }

    /// Tags this item with a semantic placement role for macOS Application menu
    /// relocation.
    pub fn role(&mut self, role: MenuActionRole) -> &mut Self {
        self.role = role;
        self
    }

    /// Invokes `on_press` only if `enabled` currently reads `true`.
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
    pub(crate) fn invoke(&self) {
        if self.enabled.read() {
            (self.on_press)();
        }
    }
}

/// A toggleable checkbox item in a desktop menu.
#[derive(Clone)]
pub struct MenuToggleItem {
    pub(crate) title: Rc<dyn Signal<Value = String>>,
    pub(crate) checked: Rc<dyn Signal<Value = bool>>,
    pub(crate) enabled: Rc<dyn Signal<Value = bool>>,
    pub(crate) shortcut: Option<KeyShortcut>,
    pub(crate) on_change: Rc<dyn Fn(bool)>,
}

impl MenuToggleItem {
    pub fn shortcut(&mut self, shortcut: KeyShortcut) -> &mut Self {
        self.shortcut = Some(shortcut);
        self
    }

    pub fn enabled(&mut self, enabled: impl Signal<Value = bool> + 'static) -> &mut Self {
        self.enabled = Rc::new(enabled);
        self
    }

    /// Toggles the item (passing `!checked.read()` to `on_change`) if currently
    /// enabled.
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
    pub(crate) fn toggle(&self) {
        if self.enabled.read() {
            let next = !self.checked.read();
            (self.on_change)(next);
        }
    }
}

/// One option inside a [`MenuRadioGroup`].
#[derive(Clone)]
pub(crate) struct MenuRadioOption {
    pub(crate) title: Rc<dyn Signal<Value = String>>,
}

/// A mutually exclusive group of radio menu items.
#[derive(Clone)]
pub struct MenuRadioGroup {
    #[cfg_attr(not(any(test, feature = "test-utils")), allow(dead_code))]
    pub(crate) group_id: u64,
    pub(crate) options: Vec<MenuRadioOption>,
    pub(crate) selected: Rc<dyn Signal<Value = Option<usize>>>,
    pub(crate) enabled: Rc<dyn Signal<Value = bool>>,
    pub(crate) on_select: Rc<dyn Fn(usize)>,
}

impl MenuRadioGroup {
    pub fn enabled(&mut self, enabled: impl Signal<Value = bool> + 'static) -> &mut Self {
        self.enabled = Rc::new(enabled);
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
    pub(crate) fn select(&self, index: usize) {
        if self.enabled.read() && index < self.options.len() {
            (self.on_select)(index);
        }
    }
}

/// A predefined OS-standard menu item with optional title override.
#[derive(Clone)]
pub struct MenuStandardEntry {
    pub(crate) kind: StandardMenuItem,
    pub(crate) title: Option<Rc<dyn Signal<Value = String>>>,
}

impl MenuStandardEntry {
    /// Overrides the default OS label for this standard item.
    pub fn title(&mut self, title: impl Signal<Value = String> + 'static) -> &mut Self {
        self.title = Some(Rc::new(title));
        self
    }
}

/// A reactive subsection of a menu whose entries are regenerated whenever its
/// tracked signals change.
#[derive(Clone)]
pub(crate) struct MenuDynamicSection {
    pub(crate) build: Rc<dyn Fn() -> Vec<MenuEntry>>,
}

#[cfg(any(test, feature = "appkit", feature = "winui"))]
impl MenuDynamicSection {
    // AppKit and WinUI splice one contiguous range per dynamic slot. Read nested
    // sections in the same effect so their signals also invalidate that range.
    pub(crate) fn build_flat(&self, strip_macos_only: bool) -> Vec<MenuEntry> {
        let mut entries = Vec::new();
        for entry in (self.build)() {
            match entry {
                MenuEntry::Dynamic(nested) => entries.extend(nested.build_flat(strip_macos_only)),
                other => entries.push(other),
            }
        }
        normalize_entries(entries, strip_macos_only)
    }

    #[cfg_attr(not(any(feature = "appkit", feature = "winui")), allow(dead_code))]
    pub(crate) fn build_flat_tray(&self, is_macos: bool) -> Vec<MenuEntry> {
        let mut entries = Vec::new();
        for entry in (self.build)() {
            match entry {
                MenuEntry::Dynamic(nested) => entries.extend(nested.build_flat_tray(is_macos)),
                other => entries.push(other),
            }
        }
        super::normalize_tray_entries(entries, is_macos)
    }
}

/// One node in a [`Menu`]'s entry list.
#[derive(Clone)]
pub(crate) enum MenuEntry {
    Action(MenuActionItem),
    Toggle(MenuToggleItem),
    RadioGroup(MenuRadioGroup),
    Submenu(Menu),
    Separator,
    Standard(MenuStandardEntry),
    Dynamic(MenuDynamicSection),
}

#[cfg(any(feature = "appkit", feature = "gtk", feature = "winui"))]
pub(crate) fn combined_enabled(
    parent: &Rc<dyn Signal<Value = bool>>,
    child: Rc<dyn Signal<Value = bool>>,
) -> Rc<dyn Signal<Value = bool>> {
    let parent = parent.clone();
    Rc::new(move || parent.read() && child.read())
}

/// A top-level menu or nested submenu.
#[derive(Clone)]
pub struct Menu {
    pub(crate) title: Rc<dyn Signal<Value = String>>,
    pub(crate) role: MenuRole,
    pub(crate) enabled: Rc<dyn Signal<Value = bool>>,
    pub(crate) entries: Vec<MenuEntry>,
}

impl Menu {
    /// Builds a reusable menu that can be added to a [`MenuBarBuilder`] via
    /// [`MenuBarBuilder::add_menu`].
    pub fn new(
        title: impl Signal<Value = String> + 'static,
        build: impl FnOnce(&mut MenuBuilder),
    ) -> Self {
        let mut builder = MenuBuilder::new();
        build(&mut builder);
        Self {
            title: Rc::new(title),
            role: MenuRole::Standard,
            enabled: Rc::new(true),
            entries: builder.entries,
        }
    }

    /// Sets the semantic role of this top-level menu (e.g. [`MenuRole::Window`]
    /// or [`MenuRole::Help`]).
    pub fn role(&mut self, role: MenuRole) -> &mut Self {
        self.role = role;
        self
    }

    /// Reactively enables or disables this menu / submenu.
    pub fn enabled(&mut self, enabled: impl Signal<Value = bool> + 'static) -> &mut Self {
        self.enabled = Rc::new(enabled);
        self
    }
}

/// Declares the entries inside a [`Menu`], submenu, or dynamic section.
pub struct MenuBuilder {
    entries: Vec<MenuEntry>,
}

impl MenuBuilder {
    pub(crate) fn new() -> Self {
        Self {
            entries: Vec::new(),
        }
    }

    pub(crate) fn into_entries(self) -> Vec<MenuEntry> {
        self.entries
    }

    /// Adds a clickable action item. Chain `.shortcut(...)`, `.enabled(...)`,
    /// or `.role(...)` on the returned handle.
    pub fn item(
        &mut self,
        title: impl Signal<Value = String> + 'static,
        on_press: impl Fn() + 'static,
    ) -> &mut MenuActionItem {
        self.entries.push(MenuEntry::Action(MenuActionItem {
            title: Rc::new(title),
            enabled: Rc::new(true),
            shortcut: None,
            role: MenuActionRole::None,
            on_press: Rc::new(on_press),
        }));
        match self.entries.last_mut() {
            Some(MenuEntry::Action(item)) => item,
            _ => unreachable!(),
        }
    }

    /// Adds a checkable toggle item driven by `checked`.
    pub fn checkbox(
        &mut self,
        title: impl Signal<Value = String> + 'static,
        checked: impl Signal<Value = bool> + 'static,
        on_change: impl Fn(bool) + 'static,
    ) -> &mut MenuToggleItem {
        self.entries.push(MenuEntry::Toggle(MenuToggleItem {
            title: Rc::new(title),
            checked: Rc::new(checked),
            enabled: Rc::new(true),
            shortcut: None,
            on_change: Rc::new(on_change),
        }));
        match self.entries.last_mut() {
            Some(MenuEntry::Toggle(item)) => item,
            _ => unreachable!(),
        }
    }

    /// Adds a mutually exclusive radio group whose checked option tracks
    /// `selected`.
    pub fn radio_group<T, I, S>(
        &mut self,
        selected: impl Signal<Value = T> + 'static,
        options: I,
        on_select: impl Fn(T) + 'static,
    ) -> &mut MenuRadioGroup
    where
        T: Clone + PartialEq + 'static,
        I: IntoIterator<Item = (T, S)>,
        S: Signal<Value = String> + 'static,
    {
        let mut values = Vec::new();
        let mut radio_options = Vec::new();
        for (value, title) in options {
            values.push(value);
            radio_options.push(MenuRadioOption {
                title: Rc::new(title),
            });
        }
        let values = Rc::new(values);
        let values_for_read = values.clone();
        let selected_index: Rc<dyn Signal<Value = Option<usize>>> = Rc::new(move || {
            let current = selected.read();
            values_for_read.iter().position(|value| *value == current)
        });
        let on_select_index: Rc<dyn Fn(usize)> = Rc::new(move |idx| {
            if let Some(value) = values.get(idx) {
                on_select(value.clone());
            }
        });
        let group_id = NEXT_RADIO_GROUP_ID.fetch_add(1, Ordering::Relaxed);
        self.entries.push(MenuEntry::RadioGroup(MenuRadioGroup {
            group_id,
            options: radio_options,
            selected: selected_index,
            enabled: Rc::new(true),
            on_select: on_select_index,
        }));
        match self.entries.last_mut() {
            Some(MenuEntry::RadioGroup(group)) => group,
            _ => unreachable!(),
        }
    }

    /// Adds a nested submenu.
    pub fn submenu(
        &mut self,
        title: impl Signal<Value = String> + 'static,
        build: impl FnOnce(&mut MenuBuilder),
    ) -> &mut Menu {
        let menu = Menu::new(title, build);
        self.entries.push(MenuEntry::Submenu(menu));
        match self.entries.last_mut() {
            Some(MenuEntry::Submenu(menu)) => menu,
            _ => unreachable!(),
        }
    }

    /// Adds a visual separator between groups of items. Redundant leading,
    /// trailing, or consecutive separators are collapsed automatically.
    pub fn separator(&mut self) -> &mut Self {
        self.entries.push(MenuEntry::Separator);
        self
    }

    /// Adds a predefined OS-standard menu command (such as Cut, Copy, Paste,
    /// Undo, Redo, Close Window, or Quit).
    pub fn standard(&mut self, kind: StandardMenuItem) -> &mut MenuStandardEntry {
        self.entries
            .push(MenuEntry::Standard(MenuStandardEntry { kind, title: None }));
        match self.entries.last_mut() {
            Some(MenuEntry::Standard(item)) => item,
            _ => unreachable!(),
        }
    }

    /// Conditionally includes a subsection of entries while `condition` reads
    /// `true`. Updates in place without rebuilding sibling menu items.
    pub fn when(
        &mut self,
        condition: impl Signal<Value = bool> + 'static,
        build: impl Fn(&mut MenuBuilder) + 'static,
    ) -> &mut Self {
        self.entries.push(MenuEntry::Dynamic(MenuDynamicSection {
            build: Rc::new(move || {
                if !condition.read() {
                    return Vec::new();
                }
                let mut builder = MenuBuilder::new();
                build(&mut builder);
                builder.entries
            }),
        }));
        self
    }

    /// Dynamically populates a subsection of entries from `signal` (for example
    /// an "Open Recent" file list). Only this subsection updates when `signal`
    /// changes.
    pub fn dynamic<T: 'static>(
        &mut self,
        signal: impl Signal<Value = T> + 'static,
        build: impl Fn(T, &mut MenuBuilder) + 'static,
    ) -> &mut Self {
        self.entries.push(MenuEntry::Dynamic(MenuDynamicSection {
            build: Rc::new(move || {
                let value = signal.read();
                let mut builder = MenuBuilder::new();
                build(value, &mut builder);
                builder.entries
            }),
        }));
        self
    }
}

/// Declares the top-level menus of a [`MenuBar`].
pub struct MenuBarBuilder {
    menus: Vec<Menu>,
}

impl MenuBarBuilder {
    fn new() -> Self {
        Self { menus: Vec::new() }
    }

    /// Appends a top-level menu. Chain `.role(...)` or `.enabled(...)` on the
    /// returned handle.
    pub fn menu(
        &mut self,
        title: impl Signal<Value = String> + 'static,
        build: impl FnOnce(&mut MenuBuilder),
    ) -> &mut Menu {
        self.menus.push(Menu::new(title, build));
        self.menus.last_mut().expect("just pushed")
    }

    /// Appends a pre-built [`Menu`].
    pub fn add_menu(&mut self, menu: Menu) -> &mut Menu {
        self.menus.push(menu);
        self.menus.last_mut().expect("just pushed")
    }
}

/// Shared, re-instantiable specification of a [`MenuBar`].
#[derive(Clone)]
pub(crate) struct MenuBarSpec {
    pub(crate) menus: Vec<Menu>,
}

/// Declarative desktop menu bar component.
///
/// Mount inside a [`Window`](super::Window) for a window-scoped menu bar, or at
/// the application root for an app-wide default menu bar.
pub struct MenuBar<P> {
    pub(crate) spec: MenuBarSpec,
    platform: PhantomData<fn() -> P>,
}

impl<P> MenuBar<P> {
    /// Declares a desktop menu bar.
    pub fn new(build: impl FnOnce(&mut MenuBarBuilder)) -> Self {
        let mut builder = MenuBarBuilder::new();
        build(&mut builder);
        Self {
            spec: MenuBarSpec {
                menus: builder.menus,
            },
            platform: PhantomData,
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
    pub(crate) fn into_spec(self) -> MenuBarSpec {
        self.spec
    }
}

/// Native host implementation for [`MenuBar`].
///
/// Implemented only by desktop backends (`AppKit`, `Gtk`, `WinUI`) and
/// `MockPlatform` — not by mobile backends (`UIKit`, `Android`).
pub trait MenuBarPlatform: Platform {
    fn mount_menu_bar(ctx: &mut SetupContext, menu_bar: MenuBar<Self>)
    where
        Self: Sized;
}

/// Marker supertrait for desktop platforms that support desktop-only APIs such
/// as [`MenuBar`] and [`SystemTray`](super::SystemTray).
pub trait DesktopPlatform: Platform + MenuBarPlatform + super::SystemTrayPlatform {}

impl<P: MenuBarPlatform> Component for MenuBar<P> {
    fn setup(self: Box<Self>, ctx: &mut SetupContext) {
        P::mount_menu_bar(ctx, *self);
    }
}

/// Normalized macOS menu bar with synthesized index-0 Application menu and
/// relocated `About` / `Preferences` / `Quit` entries.
#[cfg_attr(not(any(test, feature = "appkit")), allow(dead_code))]
pub(crate) struct ResolvedMacOsMenuBar {
    pub(crate) app_menu: Menu,
    pub(crate) menus: Vec<Menu>,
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
pub(crate) fn normalize_entries(entries: Vec<MenuEntry>, strip_macos_only: bool) -> Vec<MenuEntry> {
    let mut out = Vec::with_capacity(entries.len());
    for entry in entries {
        match entry {
            MenuEntry::Standard(std_item) if strip_macos_only && std_item.kind.is_macos_only() => {
                continue;
            }
            MenuEntry::Separator => {
                if out.is_empty() || matches!(out.last(), Some(MenuEntry::Separator)) {
                    continue;
                }
                out.push(MenuEntry::Separator);
            }
            MenuEntry::Submenu(mut submenu) => {
                submenu.entries = normalize_entries(submenu.entries, strip_macos_only);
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

/// Normalizes a [`MenuBarSpec`] for Linux/Windows: strips macOS-only
/// [`StandardMenuItem`]s and collapses redundant separators.
#[cfg_attr(
    not(any(test, feature = "gtk", feature = "winui", feature = "test-utils")),
    allow(dead_code)
)]
pub(crate) fn resolve_standard_menu_bar(spec: &MenuBarSpec) -> Vec<Menu> {
    spec.menus
        .iter()
        .cloned()
        .map(|mut menu| {
            menu.entries = normalize_entries(menu.entries, true);
            menu
        })
        .collect()
}

/// Normalizes a [`MenuBarSpec`] for macOS: extracts items with
/// `About` / `Preferences` / `Quit` roles (and macOS App-menu standard items)
/// into the synthesized index-0 Application menu, cleans up leftover
/// separators, and omits top-level menus emptied purely by relocation.
#[cfg_attr(not(any(test, feature = "appkit")), allow(dead_code))]
pub(crate) fn resolve_macos_menu_bar(spec: &MenuBarSpec, app_name: &str) -> ResolvedMacOsMenuBar {
    let mut about: Option<MenuEntry> = None;
    let mut preferences: Option<MenuEntry> = None;
    let mut quit: Option<MenuEntry> = None;
    let mut menus = Vec::with_capacity(spec.menus.len());

    for menu in &spec.menus {
        let had_entries = !menu.entries.is_empty();
        let mut relocated_any = false;
        let mut kept = Vec::with_capacity(menu.entries.len());

        for entry in &menu.entries {
            match entry {
                MenuEntry::Action(action) if action.role != MenuActionRole::None => {
                    relocated_any = true;
                    match action.role {
                        MenuActionRole::About => {
                            about.get_or_insert_with(|| MenuEntry::Action(action.clone()));
                        }
                        MenuActionRole::Preferences => {
                            preferences.get_or_insert_with(|| MenuEntry::Action(action.clone()));
                        }
                        MenuActionRole::Quit => {
                            quit.get_or_insert_with(|| MenuEntry::Action(action.clone()));
                        }
                        MenuActionRole::None => unreachable!(),
                    }
                }
                MenuEntry::Standard(std_item)
                    if std_item.kind.app_menu_role() != MenuActionRole::None
                        || std_item.kind.is_macos_only() =>
                {
                    relocated_any = true;
                    match std_item.kind.app_menu_role() {
                        MenuActionRole::About => {
                            about.get_or_insert_with(|| MenuEntry::Standard(std_item.clone()));
                        }
                        MenuActionRole::Preferences => {
                            preferences
                                .get_or_insert_with(|| MenuEntry::Standard(std_item.clone()));
                        }
                        MenuActionRole::Quit => {
                            quit.get_or_insert_with(|| MenuEntry::Standard(std_item.clone()));
                        }
                        MenuActionRole::None => {}
                    }
                }
                other => kept.push(other.clone()),
            }
        }

        let normalized = normalize_entries(kept, false);
        if had_entries && relocated_any && normalized.is_empty() {
            continue;
        }
        menus.push(Menu {
            title: menu.title.clone(),
            role: menu.role,
            enabled: menu.enabled.clone(),
            entries: normalized,
        });
    }

    let mut app_entries = Vec::new();
    app_entries.push(about.unwrap_or(MenuEntry::Standard(MenuStandardEntry {
        kind: StandardMenuItem::About,
        title: None,
    })));
    app_entries.push(MenuEntry::Separator);
    if let Some(prefs) = preferences {
        app_entries.push(prefs);
        app_entries.push(MenuEntry::Separator);
    }
    app_entries.push(MenuEntry::Standard(MenuStandardEntry {
        kind: StandardMenuItem::Services,
        title: None,
    }));
    app_entries.push(MenuEntry::Separator);
    app_entries.push(MenuEntry::Standard(MenuStandardEntry {
        kind: StandardMenuItem::Hide,
        title: None,
    }));
    app_entries.push(MenuEntry::Standard(MenuStandardEntry {
        kind: StandardMenuItem::HideOthers,
        title: None,
    }));
    app_entries.push(MenuEntry::Standard(MenuStandardEntry {
        kind: StandardMenuItem::ShowAll,
        title: None,
    }));
    app_entries.push(MenuEntry::Separator);
    app_entries.push(quit.unwrap_or(MenuEntry::Standard(MenuStandardEntry {
        kind: StandardMenuItem::Quit,
        title: None,
    })));

    ResolvedMacOsMenuBar {
        app_menu: Menu {
            title: Rc::new(app_name.to_string()),
            role: MenuRole::Standard,
            enabled: Rc::new(true),
            entries: normalize_entries(app_entries, false),
        },
        menus,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct DummyPlatform;

    #[test]
    fn nested_dynamic_sections_follow_the_inner_signal() {
        let scope = kale_core::ReactiveScope::new();
        let show = scope.create_signal(false);
        let mut builder = MenuBuilder::new();
        let condition = show.clone();
        builder.when(true, move |outer| {
            outer.when(condition.clone(), |inner| {
                inner.item("Inspect", || {});
            });
        });
        let MenuEntry::Dynamic(section) = &builder.entries[0] else {
            unreachable!()
        };
        assert!(section.build_flat(true).is_empty());
        show.update(true);
        assert!(matches!(
            section.build_flat(true).as_slice(),
            [MenuEntry::Action(_)]
        ));
    }

    #[test]
    fn normalizes_leading_trailing_and_consecutive_separators() {
        let bar = MenuBar::<DummyPlatform>::new(|bar| {
            bar.menu("File", |m| {
                m.separator();
                m.separator();
                m.item("Open", || {});
                m.separator();
                m.separator();
                m.standard(StandardMenuItem::Hide);
                m.separator();
                m.item("Close", || {});
                m.separator();
            });
        });

        let resolved = resolve_standard_menu_bar(&bar.spec);
        assert_eq!(resolved.len(), 1);
        let entries = &resolved[0].entries;
        assert_eq!(entries.len(), 3);
        assert!(matches!(entries[0], MenuEntry::Action(_)));
        assert!(matches!(entries[1], MenuEntry::Separator));
        assert!(matches!(entries[2], MenuEntry::Action(_)));
    }

    #[test]
    fn macos_relocates_app_roles_and_omits_emptied_help_menu() {
        let bar = MenuBar::<DummyPlatform>::new(|bar| {
            bar.menu("File", |m| {
                m.item("New", || {});
                m.separator();
                m.item("Settings…", || {}).role(MenuActionRole::Preferences);
                m.separator();
                m.item("Quit", || {}).role(MenuActionRole::Quit);
            });
            bar.menu("Help", |m| {
                m.item("About Notes", || {}).role(MenuActionRole::About);
            })
            .role(MenuRole::Help);
        });

        let resolved = resolve_macos_menu_bar(&bar.spec, "Notes");
        assert_eq!(resolved.app_menu.title.read(), "Notes");
        // App menu has: About, sep, Preferences, sep, Services, sep, Hide, HideOthers, ShowAll, sep, Quit
        assert_eq!(resolved.app_menu.entries.len(), 11);
        match &resolved.app_menu.entries[0] {
            MenuEntry::Action(a) => assert_eq!(a.title.read(), "About Notes"),
            _ => panic!("expected relocated About action"),
        }
        match &resolved.app_menu.entries[2] {
            MenuEntry::Action(a) => assert_eq!(a.title.read(), "Settings…"),
            _ => panic!("expected relocated Preferences action"),
        }
        match &resolved.app_menu.entries[10] {
            MenuEntry::Action(a) => assert_eq!(a.title.read(), "Quit"),
            _ => panic!("expected relocated Quit action"),
        }

        // Help menu was emptied by relocation so it is omitted; File retains only "New" with no trailing separator.
        assert_eq!(resolved.menus.len(), 1);
        assert_eq!(resolved.menus[0].title.read(), "File");
        assert_eq!(resolved.menus[0].entries.len(), 1);
    }

    #[test]
    fn radio_group_tracks_selected_value_and_dispatches_typed_callback() {
        use kale_core::ReactiveScope;
        use std::cell::RefCell;

        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        enum Mode {
            System,
            Light,
            Dark,
        }

        let scope = ReactiveScope::new();
        let mode = scope.create_signal(Mode::Light);
        let picked = Rc::new(RefCell::new(None));
        let picked_cb = picked.clone();

        let bar = MenuBar::<DummyPlatform>::new(|bar| {
            bar.menu("View", |m| {
                m.radio_group(
                    mode.clone(),
                    [
                        (Mode::System, "System"),
                        (Mode::Light, "Light"),
                        (Mode::Dark, "Dark"),
                    ],
                    move |next| *picked_cb.borrow_mut() = Some(next),
                );
            });
        });

        let MenuEntry::RadioGroup(group) = &bar.spec.menus[0].entries[0] else {
            panic!("expected radio group");
        };
        assert_eq!(group.selected.read(), Some(1));
        group.select(2);
        assert_eq!(*picked.borrow(), Some(Mode::Dark));
        mode.update(Mode::Dark);
        assert_eq!(group.selected.read(), Some(2));
    }
}
