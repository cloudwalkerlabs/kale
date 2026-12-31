//! Headless [`MockPlatform`] and [`TestHarness`] for unit-testing reactive
//! components in `cargo test` without a display server, simulator, or emulator.

use crate::inter_app::{
    ActivationEvent, ActivationEvents, ActivationSender, Backend as InterAppBackend, ExternalApps,
    InterAppError, ShareContent, ShareOutcome, Task as InterAppTask,
};
use crate::widgets::box_with_bounds::publication::PendingBounds;
mod notifications;
mod permissions;
use crate::notifications::{NotificationId, Notifications, OpenEvents, OpenSender};
use crate::widgets::stack::StackPadding;
use crate::widgets::{
    APP_LIFECYCLE, Accessibility, Alert, AlertAction, AlertPlatform, Alignment, AppLifecycle,
    Button, ButtonRole, COLOR_SCHEME, CONTENT_BOUNDS, CONTENT_INSETS, Canvas, CanvasSize, Color,
    ColorScheme, CommonFlex, CommonWindow, ContentBounds, ContentFit, ContextMenu,
    ContextMenuPlatform, DesktopPlatform, Divider, DividerOrientation, DockVisibility, DrawCommand,
    DrawContext, DrawerPlatform, Edit, FocusHandle, FontFamily, FontWeight, HostedView, Image,
    ImageCodec, KeyShortcut, LAYOUT_DIRECTION, LOCALE, Label, LayoutDirection, List,
    ListComparator, ListData, ListItems, ListOrientation, ListRow, ListState, Menu, MenuActionRole,
    MenuBar, MenuBarPlatform, MenuEntry, MenuItem, MenuRole, Modifier, NativeAccessibility,
    NativeDivider, NativePressable, NativeView, NativeViewRegistry, NavBarAction, NavigationDrawer,
    NavigationPlatform, NavigationStack, Picker, Platform, Pressable, ProgressIndicator,
    RecordingDrawContext, ReturnKey, RichLabel, RichText, SHORTCUT_REGISTRY, ScrollDirection,
    ScrollView, SecureInput, Sheet, SheetPlatform, ShortcutRegistry, Slider, Stack,
    StackWithBounds, StandardMenuItem, SurfaceStyle, SystemTray, SystemTrayPlatform, TabPlatform,
    TabView, TextAlignment, TextEditor, TextInput, ToastController, ToastHost, ToastPlatform,
    Toggle, TrayEvent, TrayEventHandlers, TrayIcon, VectorAsset, WINDOW_INSETS, WindowIcon,
    WindowInsets, WithModifier, bind_routes, bind_sheet, bind_tabs, mount_drawer_panes,
    normalize_entries, normalize_tray_entries, provide_toast, resolve_standard_menu_bar,
    row_content, row_factory,
};
use kale_core::{
    BoxedComponent, Component, ComponentId, ContextKey, FunctionTracker, ReactiveScope,
    ReadStoredSignal, SetupContext, Signal, StoredSignal,
};
pub use notifications::{MockNotifications, NotificationOperation};
pub use permissions::MockPermissions;
use std::cell::RefCell;
use std::error::Error;
use std::ops::Range;
use std::rc::Rc;
use std::task::{Context, Waker};

/// Identifies the widget kind represented by a [`MockView`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MockKind {
    Root,
    Window,
    Flex,
    Stack,
    Label,
    Button,
    Canvas,
    Pressable,
    Divider,
    Image,
    ProgressIndicator,
    TextInput,
    SecureInput,
    Slider,
    Toggle,
    Picker,
    ScrollView,
    List,
    NavigationStack,
    NavigationDrawer,
    TabView,
    ContextMenu,
    Sheet,
    Alert,
    Toast,
}

/// In-memory state of a single [`MockView`].
pub struct MockNode {
    pub kind: MockKind,
    pub text: String,
    pub rich_text: Option<RichText>,
    pub detail: String,
    pub visible: bool,
    pub enabled: bool,
    pub read_only: bool,
    pub focused: bool,
    pub window_min_size: ContentBounds,
    pub window_icon: Option<WindowIcon>,
    /// Whether a secure field currently shows plain text.
    pub revealed: bool,
    pub selectable: bool,
    pub checked: Option<bool>,
    pub selected: Option<usize>,
    pub pressable_selected: bool,
    pub options: Vec<String>,
    pub slider_value: Option<usize>,
    pub progress: Option<usize>,
    pub accessibility: Option<Accessibility>,
    pub tooltip: Option<String>,
    pub editor: Option<TextEditor>,
    pub color: Option<Color>,
    pub placeholder_color: Option<Color>,
    pub font_size: Option<f64>,
    pub font_weight: Option<FontWeight>,
    pub font_family: Option<FontFamily>,
    pub button_role: ButtonRole,
    pub button_accent: Option<Color>,
    pub accent: Option<Color>,
    pub color_scheme_override: Option<ColorScheme>,
    pub vector_asset: Option<VectorAsset>,
    pub tint: Option<Color>,
    pub content_fit: Option<ContentFit>,
    pub layout_invalidations: usize,
    pub canvas_invalidations: usize,
    pub children: Vec<(ComponentId, MockView)>,
    box_bounds: Option<(PendingBounds, StackPadding)>,
    canvas_draw: Option<Rc<dyn Fn(CanvasSize) -> Vec<DrawCommand>>>,
    on_press: Option<Rc<dyn Fn()>>,
    on_toggle: Option<Rc<dyn Fn(bool)>>,
    on_select: Option<Rc<dyn Fn(usize)>>,
    on_slide: Option<Rc<dyn Fn(usize)>>,
    on_submit: Option<Rc<dyn Fn()>>,
    report_focus: Option<Rc<dyn Fn(bool)>>,
    on_close_request: Option<Rc<dyn Fn() -> bool>>,
    on_input: Option<crate::widgets::InputHandler>,
    alert_actions: Vec<AlertAction>,
    alert_open: Option<StoredSignal<bool>>,
    toast_id: Option<u64>,
    toast_action_label: Option<String>,
    toast_controller: Option<ToastController>,
    menu_items: Vec<MenuItem>,
    menu_bar_stack: Option<MockMenuBarStack>,
    pub sheet_options: Option<crate::widgets::SheetOptions>,
    dismiss_sheet: Option<Rc<dyn Fn()>>,
    pub drawer_open: bool,
    pub drawer_width: Option<f32>,
    dismiss_drawer: Option<Rc<dyn Fn()>>,
}

impl MockNode {
    fn new(kind: MockKind) -> Self {
        Self {
            kind,
            text: String::new(),
            rich_text: None,
            detail: String::new(),
            visible: true,
            enabled: true,
            read_only: false,
            focused: false,
            window_min_size: ContentBounds::ZERO,
            window_icon: None,
            revealed: false,
            selectable: false,
            checked: None,
            selected: None,
            pressable_selected: false,
            options: Vec::new(),
            slider_value: None,
            progress: None,
            accessibility: None,
            tooltip: None,
            editor: None,
            color: None,
            placeholder_color: None,
            font_size: None,
            font_weight: None,
            font_family: None,
            button_role: ButtonRole::Default,
            button_accent: None,
            accent: None,
            color_scheme_override: None,
            vector_asset: None,
            tint: None,
            content_fit: None,
            layout_invalidations: 0,
            canvas_invalidations: 0,
            children: Vec::new(),
            box_bounds: None,
            canvas_draw: None,
            on_press: None,
            on_toggle: None,
            on_select: None,
            on_slide: None,
            on_submit: None,
            report_focus: None,
            on_close_request: None,
            on_input: None,
            alert_actions: Vec::new(),
            alert_open: None,
            toast_id: None,
            toast_action_label: None,
            toast_controller: None,
            menu_items: Vec::new(),
            menu_bar_stack: None,
            sheet_options: None,
            dismiss_sheet: None,
            drawer_open: false,
            drawer_width: None,
            dismiss_drawer: None,
        }
    }

    /// Returns the effective font family for this view, defaulting to
    /// [`FontFamily::System`] when neither an explicit prop nor a theme set one.
    pub fn resolved_font_family(&self) -> FontFamily {
        self.font_family.unwrap_or_default()
    }
}

/// Handle to a node in the headless mock view tree.
#[derive(Clone)]
pub struct MockView(Rc<RefCell<MockNode>>);

impl PartialEq for MockView {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for MockView {}

impl MockView {
    pub(crate) fn new(kind: MockKind) -> Self {
        Self(Rc::new(RefCell::new(MockNode::new(kind))))
    }

    pub fn borrow(&self) -> std::cell::Ref<'_, MockNode> {
        self.0.borrow()
    }

    pub fn borrow_mut(&self) -> std::cell::RefMut<'_, MockNode> {
        self.0.borrow_mut()
    }

    /// Runs a [`MockKind::Canvas`] view's draw callback at `size` and returns
    /// the recorded [`DrawCommand`]s.
    pub fn draw_canvas(&self, size: CanvasSize) -> Vec<DrawCommand> {
        let draw = self.0.borrow().canvas_draw.clone();
        draw.map(|f| f(size)).unwrap_or_default()
    }

    /// Delivers a simulated local allocation after mock layout.
    pub fn allocate_box(&self, bounds: ContentBounds) {
        let Some((pending, padding)) = self.0.borrow().box_bounds.clone() else {
            return;
        };
        let (_, _, width, height) = padding.content_frame((bounds.width, bounds.height));
        if pending.record(width, height) {
            pending.publish();
        }
    }

    fn insert_child(&self, scope: &ReactiveScope, id: ComponentId, child: MockView) {
        let mut node = self.0.borrow_mut();
        if let Some(existing) = node.children.iter_mut().find(|(cid, _)| *cid == id) {
            existing.1 = child;
            return;
        }
        let pos = node
            .children
            .binary_search_by(|(cid, _)| scope.compare_components(*cid, id))
            .unwrap_or_else(|pos| pos);
        node.children.insert(pos, (id, child));
    }

    fn remove_child(&self, id: ComponentId, child: &MockView) {
        let mut node = self.0.borrow_mut();
        if let Some(pos) = node
            .children
            .iter()
            .position(|(cid, v)| *cid == id && v == child)
        {
            node.children.remove(pos);
        }
    }

    fn visit_visible(&self, f: &mut impl FnMut(&MockView)) {
        if !self.0.borrow().visible {
            return;
        }
        f(self);
        let children: Vec<MockView> = self
            .0
            .borrow()
            .children
            .iter()
            .map(|(_, v)| v.clone())
            .collect();
        for child in children {
            child.visit_visible(f);
        }
    }
}

impl NativeAccessibility for MockView {
    fn bind_accessibility(
        ctx: &SetupContext,
        view: Self,
        value: Rc<dyn Signal<Value = Accessibility>>,
    ) {
        ctx.create_effect(move |_, _| {
            view.borrow_mut().accessibility = Some(value.read());
        });
    }

    fn bind_tooltip(ctx: &SetupContext, view: Self, value: Rc<dyn Signal<Value = String>>) {
        ctx.create_effect(move |_, _| {
            let text = value.read();
            view.borrow_mut().tooltip = (!text.is_empty()).then_some(text);
        });
    }
}

static VIEW_REGISTRY_KEY: ContextKey<Rc<dyn NativeViewRegistry<MockView>>> = ContextKey::new();
static OVERLAY_ROOT_KEY: ContextKey<MockView> = ContextKey::new();
static MOCK_BOUNDS_SIGNAL: ContextKey<StoredSignal<ContentBounds>> = ContextKey::new();
static APP_MENU_BAR_STACK: ContextKey<MockMenuBarStack> = ContextKey::new();
static WINDOW_MENU_BAR_STACK: ContextKey<MockMenuBarStack> = ContextKey::new();
static APP_TRAY_ITEMS: ContextKey<MockTrayStore> = ContextKey::new();

type MockMenuBarStack = Rc<RefCell<Vec<(u64, LiveMockMenuBar)>>>;
type MockTrayStore = Rc<RefCell<Vec<(u64, LiveMockTray)>>>;

static NEXT_MOCK_MENU_BAR_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
static NEXT_MOCK_TRAY_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

thread_local! {
    static MOCK_QUIT_COUNT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Snapshot of a mounted [`SystemTray`] item on [`MockPlatform`].
#[derive(Clone, Debug, PartialEq)]
pub struct MockTraySnapshot {
    pub id: Option<String>,
    pub icon: TrayIcon,
    pub title: Option<String>,
    pub tooltip: Option<String>,
    pub visible: bool,
    pub keep_alive: bool,
    pub dock_visibility: DockVisibility,
    pub menu_on_left_click: bool,
    pub menu: Option<Vec<MockMenuEntrySnapshot>>,
}

#[derive(Clone)]
struct LiveMockTray {
    id: Option<String>,
    icon: Rc<RefCell<TrayIcon>>,
    title: Rc<RefCell<Option<String>>>,
    tooltip: Rc<RefCell<Option<String>>>,
    visible: Rc<RefCell<bool>>,
    keep_alive: bool,
    dock_visibility: Rc<RefCell<DockVisibility>>,
    menu_on_left_click: bool,
    menu_items: Option<Rc<RefCell<Vec<LiveMockMenuItem>>>>,
    handlers: TrayEventHandlers,
}

impl LiveMockTray {
    fn snapshot(&self) -> MockTraySnapshot {
        MockTraySnapshot {
            id: self.id.clone(),
            icon: self.icon.borrow().clone(),
            title: self.title.borrow().clone(),
            tooltip: self.tooltip.borrow().clone(),
            visible: *self.visible.borrow(),
            keep_alive: self.keep_alive,
            dock_visibility: *self.dock_visibility.borrow(),
            menu_on_left_click: self.menu_on_left_click,
            menu: self
                .menu_items
                .as_ref()
                .map(|items| snapshot_mock_items(&items.borrow())),
        }
    }
}

/// Kind and state of one entry in a [`MockMenuSnapshot`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MockMenuEntryKind {
    Action { role: MenuActionRole },
    Toggle { checked: bool },
    Radio { group_id: u64, checked: bool },
    Submenu(Vec<MockMenuEntrySnapshot>),
    Separator,
    Standard(StandardMenuItem),
}

/// Snapshot of one entry inside a [`MockMenuSnapshot`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MockMenuEntrySnapshot {
    pub title: String,
    pub enabled: bool,
    pub shortcut: Option<KeyShortcut>,
    pub kind: MockMenuEntryKind,
}

/// Snapshot of one top-level menu in a [`MenuBar`] mounted on [`MockPlatform`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MockMenuSnapshot {
    pub title: String,
    pub role: MenuRole,
    pub enabled: bool,
    pub entries: Vec<MockMenuEntrySnapshot>,
}

enum LiveMockMenuItem {
    Action {
        title: Rc<RefCell<String>>,
        enabled: Rc<RefCell<bool>>,
        shortcut: Option<KeyShortcut>,
        role: MenuActionRole,
        on_invoke: Rc<dyn Fn()>,
    },
    Toggle {
        title: Rc<RefCell<String>>,
        checked: Rc<RefCell<bool>>,
        enabled: Rc<RefCell<bool>>,
        shortcut: Option<KeyShortcut>,
        on_invoke: Rc<dyn Fn()>,
    },
    Radio {
        group_id: u64,
        title: Rc<RefCell<String>>,
        checked: Rc<RefCell<bool>>,
        enabled: Rc<RefCell<bool>>,
        on_invoke: Rc<dyn Fn()>,
    },
    Submenu(LiveMockMenu),
    Separator,
    Standard {
        kind: StandardMenuItem,
        title: Rc<RefCell<String>>,
        shortcut: Option<KeyShortcut>,
        tray_quit: bool,
    },
    Dynamic(Rc<RefCell<Vec<LiveMockMenuItem>>>),
}

#[derive(Clone)]
struct LiveMockMenu {
    title: Rc<RefCell<String>>,
    role: MenuRole,
    enabled: Rc<RefCell<bool>>,
    items: Rc<RefCell<Vec<LiveMockMenuItem>>>,
}

#[derive(Clone)]
struct LiveMockMenuBar {
    menus: Vec<LiveMockMenu>,
}

impl LiveMockMenu {
    fn snapshot(&self) -> MockMenuSnapshot {
        MockMenuSnapshot {
            title: self.title.borrow().clone(),
            role: self.role,
            enabled: *self.enabled.borrow(),
            entries: snapshot_mock_items(&self.items.borrow()),
        }
    }
}

impl LiveMockMenuBar {
    fn snapshot(&self) -> Vec<MockMenuSnapshot> {
        self.menus.iter().map(LiveMockMenu::snapshot).collect()
    }

    fn find_invoker(&self, path: &[&str]) -> Option<Rc<dyn Fn()>> {
        let (&head, rest) = path.split_first()?;
        let menu = self
            .menus
            .iter()
            .find(|m| *m.enabled.borrow() && m.title.borrow().as_str() == head)?;
        find_mock_item_invoker(&menu.items.borrow(), rest)
    }
}

fn snapshot_mock_items(items: &[LiveMockMenuItem]) -> Vec<MockMenuEntrySnapshot> {
    let mut out = Vec::new();
    for item in items {
        match item {
            LiveMockMenuItem::Action {
                title,
                enabled,
                shortcut,
                role,
                ..
            } => out.push(MockMenuEntrySnapshot {
                title: title.borrow().clone(),
                enabled: *enabled.borrow(),
                shortcut: *shortcut,
                kind: MockMenuEntryKind::Action { role: *role },
            }),
            LiveMockMenuItem::Toggle {
                title,
                checked,
                enabled,
                shortcut,
                ..
            } => out.push(MockMenuEntrySnapshot {
                title: title.borrow().clone(),
                enabled: *enabled.borrow(),
                shortcut: *shortcut,
                kind: MockMenuEntryKind::Toggle {
                    checked: *checked.borrow(),
                },
            }),
            LiveMockMenuItem::Radio {
                group_id,
                title,
                checked,
                enabled,
                ..
            } => out.push(MockMenuEntrySnapshot {
                title: title.borrow().clone(),
                enabled: *enabled.borrow(),
                shortcut: None,
                kind: MockMenuEntryKind::Radio {
                    group_id: *group_id,
                    checked: *checked.borrow(),
                },
            }),
            LiveMockMenuItem::Submenu(sub) => out.push(MockMenuEntrySnapshot {
                title: sub.title.borrow().clone(),
                enabled: *sub.enabled.borrow(),
                shortcut: None,
                kind: MockMenuEntryKind::Submenu(snapshot_mock_items(&sub.items.borrow())),
            }),
            LiveMockMenuItem::Separator => {
                if !out.is_empty()
                    && !matches!(
                        out.last().map(|e| &e.kind),
                        Some(MockMenuEntryKind::Separator)
                    )
                {
                    out.push(MockMenuEntrySnapshot {
                        title: String::new(),
                        enabled: false,
                        shortcut: None,
                        kind: MockMenuEntryKind::Separator,
                    });
                }
            }
            LiveMockMenuItem::Standard {
                kind,
                title,
                shortcut,
                ..
            } => out.push(MockMenuEntrySnapshot {
                title: title.borrow().clone(),
                enabled: *kind != StandardMenuItem::Preferences,
                shortcut: *shortcut,
                kind: MockMenuEntryKind::Standard(*kind),
            }),
            LiveMockMenuItem::Dynamic(slot) => {
                for entry in snapshot_mock_items(&slot.borrow()) {
                    if matches!(entry.kind, MockMenuEntryKind::Separator)
                        && (out.is_empty()
                            || matches!(
                                out.last().map(|e| &e.kind),
                                Some(MockMenuEntryKind::Separator)
                            ))
                    {
                        continue;
                    }
                    out.push(entry);
                }
            }
        }
    }
    while matches!(
        out.last().map(|e| &e.kind),
        Some(MockMenuEntryKind::Separator)
    ) {
        out.pop();
    }
    out
}

fn find_mock_shortcut(items: &[LiveMockMenuItem], key: KeyShortcut) -> Option<Rc<dyn Fn()>> {
    items.iter().rev().find_map(|item| match item {
        LiveMockMenuItem::Action {
            shortcut,
            enabled,
            on_invoke,
            ..
        }
        | LiveMockMenuItem::Toggle {
            shortcut,
            enabled,
            on_invoke,
            ..
        } if *shortcut == Some(key) && *enabled.borrow() => Some(on_invoke.clone()),
        LiveMockMenuItem::Submenu(menu) if *menu.enabled.borrow() => {
            find_mock_shortcut(&menu.items.borrow(), key)
        }
        LiveMockMenuItem::Dynamic(slot) => find_mock_shortcut(&slot.borrow(), key),
        _ => None,
    })
}

fn find_mock_item_invoker(items: &[LiveMockMenuItem], path: &[&str]) -> Option<Rc<dyn Fn()>> {
    let (&head, rest) = path.split_first()?;
    for item in items {
        match item {
            LiveMockMenuItem::Dynamic(slot) => {
                if let Some(cb) = find_mock_item_invoker(&slot.borrow(), path) {
                    return Some(cb);
                }
            }
            LiveMockMenuItem::Submenu(sub) if !rest.is_empty() => {
                if *sub.enabled.borrow()
                    && sub.title.borrow().as_str() == head
                    && let Some(cb) = find_mock_item_invoker(&sub.items.borrow(), rest)
                {
                    return Some(cb);
                }
            }
            LiveMockMenuItem::Action {
                title,
                enabled,
                on_invoke,
                ..
            } if rest.is_empty() => {
                if *enabled.borrow() && title.borrow().as_str() == head {
                    return Some(on_invoke.clone());
                }
            }
            LiveMockMenuItem::Toggle {
                title,
                enabled,
                on_invoke,
                ..
            } if rest.is_empty() => {
                if *enabled.borrow() && title.borrow().as_str() == head {
                    return Some(on_invoke.clone());
                }
            }
            LiveMockMenuItem::Radio {
                title,
                enabled,
                on_invoke,
                ..
            } if rest.is_empty() => {
                if *enabled.borrow() && title.borrow().as_str() == head {
                    return Some(on_invoke.clone());
                }
            }
            LiveMockMenuItem::Standard {
                title,
                tray_quit: true,
                ..
            } if rest.is_empty() && title.borrow().as_str() == head => {
                return Some(Rc::new(MockPlatform::quit_app));
            }
            _ => {}
        }
    }
    None
}

fn mount_mock_entries(
    ctx: &SetupContext,
    entries: Vec<MenuEntry>,
    is_tray: bool,
) -> Vec<LiveMockMenuItem> {
    let mut out = Vec::new();
    for entry in entries {
        match entry {
            MenuEntry::Action(action) => {
                let title = Rc::new(RefCell::new(String::new()));
                let enabled = Rc::new(RefCell::new(true));
                let title_slot = title.clone();
                let title_sig = action.title.clone();
                ctx.create_effect(move |_, _| {
                    *title_slot.borrow_mut() = title_sig.read();
                });
                let enabled_slot = enabled.clone();
                let enabled_sig = action.enabled.clone();
                ctx.create_effect(move |_, _| {
                    *enabled_slot.borrow_mut() = enabled_sig.read();
                });
                let shortcut = action.shortcut;
                let role = action.role;
                let on_invoke: Rc<dyn Fn()> = Rc::new(move || action.invoke());
                out.push(LiveMockMenuItem::Action {
                    title,
                    enabled,
                    shortcut,
                    role,
                    on_invoke,
                });
            }
            MenuEntry::Toggle(toggle) => {
                let title = Rc::new(RefCell::new(String::new()));
                let checked = Rc::new(RefCell::new(false));
                let enabled = Rc::new(RefCell::new(true));
                let title_slot = title.clone();
                let title_sig = toggle.title.clone();
                ctx.create_effect(move |_, _| {
                    *title_slot.borrow_mut() = title_sig.read();
                });
                let checked_slot = checked.clone();
                let checked_sig = toggle.checked.clone();
                ctx.create_effect(move |_, _| {
                    *checked_slot.borrow_mut() = checked_sig.read();
                });
                let enabled_slot = enabled.clone();
                let enabled_sig = toggle.enabled.clone();
                ctx.create_effect(move |_, _| {
                    *enabled_slot.borrow_mut() = enabled_sig.read();
                });
                let shortcut = toggle.shortcut;
                let on_invoke: Rc<dyn Fn()> = Rc::new(move || toggle.toggle());
                out.push(LiveMockMenuItem::Toggle {
                    title,
                    checked,
                    enabled,
                    shortcut,
                    on_invoke,
                });
            }
            MenuEntry::RadioGroup(group) => {
                let group = Rc::new(group);
                for (index, option) in group.options.iter().enumerate() {
                    let title = Rc::new(RefCell::new(String::new()));
                    let checked = Rc::new(RefCell::new(false));
                    let enabled = Rc::new(RefCell::new(true));
                    let title_slot = title.clone();
                    let title_sig = option.title.clone();
                    ctx.create_effect(move |_, _| {
                        *title_slot.borrow_mut() = title_sig.read();
                    });
                    let checked_slot = checked.clone();
                    let selected_sig = group.selected.clone();
                    ctx.create_effect(move |_, _| {
                        *checked_slot.borrow_mut() = selected_sig.read() == Some(index);
                    });
                    let enabled_slot = enabled.clone();
                    let enabled_sig = group.enabled.clone();
                    ctx.create_effect(move |_, _| {
                        *enabled_slot.borrow_mut() = enabled_sig.read();
                    });
                    let group_cb = group.clone();
                    let on_invoke: Rc<dyn Fn()> = Rc::new(move || group_cb.select(index));
                    out.push(LiveMockMenuItem::Radio {
                        group_id: group.group_id,
                        title,
                        checked,
                        enabled,
                        on_invoke,
                    });
                }
            }
            MenuEntry::Submenu(submenu) => {
                out.push(LiveMockMenuItem::Submenu(mount_mock_menu(
                    ctx, submenu, is_tray,
                )));
            }
            MenuEntry::Separator => out.push(LiveMockMenuItem::Separator),
            MenuEntry::Standard(std_item) => {
                let title = Rc::new(RefCell::new(std_item.kind.default_title(None)));
                if let Some(title_sig) = std_item.title {
                    let title_slot = title.clone();
                    ctx.create_effect(move |_, _| {
                        *title_slot.borrow_mut() = title_sig.read();
                    });
                }
                out.push(LiveMockMenuItem::Standard {
                    kind: std_item.kind,
                    title,
                    shortcut: std_item.kind.default_shortcut(),
                    tray_quit: is_tray && std_item.kind == StandardMenuItem::Quit,
                });
            }
            MenuEntry::Dynamic(section) => {
                let slot: Rc<RefCell<Vec<LiveMockMenuItem>>> = Rc::new(RefCell::new(Vec::new()));
                let parent = ctx.component_id();
                let child_scope: Rc<RefCell<Option<ComponentId>>> = Rc::new(RefCell::new(None));
                let slot_for_effect = slot.clone();
                let child_for_effect = child_scope.clone();
                ctx.create_effect(move |scope, _| {
                    let entries = (section.build)();
                    let entries = if is_tray {
                        normalize_tray_entries(entries, false)
                    } else {
                        normalize_entries(entries, true)
                    };
                    if let Some(prev) = child_for_effect.borrow_mut().take() {
                        scope.dispose_component(prev);
                    }
                    let (id, mounted) = scope.setup_child(parent, |child_ctx| {
                        mount_mock_entries(child_ctx, entries, is_tray)
                    });
                    *child_for_effect.borrow_mut() = Some(id);
                    *slot_for_effect.borrow_mut() = mounted;
                });
                let scope_for_cleanup = ctx.scope();
                ctx.on_cleanup(move || {
                    if let Some(prev) = child_scope.borrow_mut().take() {
                        scope_for_cleanup.dispose_component(prev);
                    }
                });
                out.push(LiveMockMenuItem::Dynamic(slot));
            }
        }
    }
    out
}

fn mount_mock_menu(ctx: &SetupContext, menu: Menu, is_tray: bool) -> LiveMockMenu {
    let title = Rc::new(RefCell::new(String::new()));
    let enabled = Rc::new(RefCell::new(true));
    let title_slot = title.clone();
    let title_sig = menu.title.clone();
    ctx.create_effect(move |_, _| {
        *title_slot.borrow_mut() = title_sig.read();
    });
    let enabled_slot = enabled.clone();
    let enabled_sig = menu.enabled.clone();
    ctx.create_effect(move |_, _| {
        *enabled_slot.borrow_mut() = enabled_sig.read();
    });
    let items = Rc::new(RefCell::new(mount_mock_entries(ctx, menu.entries, is_tray)));
    LiveMockMenu {
        title,
        role: menu.role,
        enabled,
        items,
    }
}

struct MockRegistry {
    scope: ReactiveScope,
    parent: MockView,
}

impl NativeViewRegistry<MockView> for MockRegistry {
    fn update_view(&self, component_id: ComponentId, view: MockView, _modifier: Modifier) {
        self.parent.insert_child(&self.scope, component_id, view);
    }

    fn clear_view(&self, component_id: ComponentId, view: MockView) {
        self.parent.remove_child(component_id, &view);
    }
}

/// Headless [`Platform`] implementation backed by an in-memory [`MockView`] tree.
pub struct MockPlatform;

impl Platform for MockPlatform {
    type NativeViewHandle = MockView;
    type ImageCodec = MockImageCodec;
    type Button = MockButton;
    type Canvas = MockCanvas;
    type Pressable = MockPressable;
    type Divider = MockDivider;
    type Label = MockLabel;
    type Image = MockImage;
    type ProgressIndicator = MockProgressIndicator;
    type TextInput = MockTextInput;
    type SecureInput = MockSecureInput;
    type Slider = MockSlider;
    type Toggle = MockToggle;
    type Picker = MockPicker;
    type ScrollView = MockScrollView;
    type Stack = MockStack;
    type Window = MockWindow;
    type List = MockList;
    type Flex = MockFlex;

    fn native_view_registry_key() -> &'static ContextKey<Rc<dyn NativeViewRegistry<MockView>>> {
        &VIEW_REGISTRY_KEY
    }

    fn run_app(setup: impl FnOnce(&mut SetupContext) + 'static) {
        let _harness = TestHarness::new(setup);
    }

    #[allow(deprecated)]
    fn register_back_handler(_on_back: impl FnMut() -> bool + 'static) {}
}

pub struct MockImageCodec;

impl ImageCodec for MockImageCodec {
    type NativeHandle = Vec<u8>;

    fn decode_static(
        data: &'static [u8],
    ) -> Result<Self::NativeHandle, Box<dyn Error + Send + Sync>> {
        Ok(data.to_vec())
    }

    fn decode_owned(data: Vec<u8>) -> Result<Self::NativeHandle, Box<dyn Error + Send + Sync>> {
        Ok(data)
    }
}

macro_rules! mock_view_type {
    ($name:ident) => {
        pub struct $name(NativeView<MockView, MockView>);

        impl WithModifier for $name {
            fn modifier(self, modifier: Modifier) -> Self {
                Self(self.0.modifier(modifier))
            }
        }

        impl Component for $name {
            fn setup(self: Box<Self>, ctx: &mut SetupContext) {
                self.0.setup_in_component(ctx);
            }
        }
    };
}

mock_view_type!(MockLabel);

impl MockLabel {
    fn base(
        update: impl FnMut(&mut MockView, &ReactiveScope) + 'static,
    ) -> NativeView<MockView, MockView> {
        NativeView::from_parts(
            |_| MockView::new(MockKind::Label),
            |v| v,
            update,
            Modifier::default(),
            &VIEW_REGISTRY_KEY,
        )
        .bind_theme_default("color", |view, ctx, theme| {
            ctx.create_effect(move |_, _| {
                view.borrow_mut().color = Some(theme.read().colors.text_primary);
            });
        })
        .bind_theme_default("font_size", |view, ctx, theme| {
            ctx.create_effect(move |_, prev: Option<f64>| {
                let size = theme.read().typography.body.font_size;
                if prev != Some(size) {
                    let mut node = view.borrow_mut();
                    node.font_size = Some(size);
                    node.layout_invalidations += 1;
                }
                size
            });
        })
        .bind_theme_default("font_weight", |view, ctx, theme| {
            ctx.create_effect(move |_, prev: Option<FontWeight>| {
                let weight = theme.read().typography.body.font_weight;
                if prev != Some(weight) {
                    let mut node = view.borrow_mut();
                    node.font_weight = Some(weight);
                    node.layout_invalidations += 1;
                }
                weight
            });
        })
        .bind_theme_default("font_family", |view, ctx, theme| {
            ctx.create_effect(move |_, prev: Option<FontFamily>| {
                let family = theme.read().typography.body.font_family;
                if prev != Some(family) {
                    let mut node = view.borrow_mut();
                    node.font_family = Some(family);
                    node.layout_invalidations += 1;
                }
                family
            });
        })
    }
}

impl RichLabel for MockLabel {
    fn rich(text: impl Signal<Value = RichText> + 'static) -> Self {
        Self(Self::base(|_, _| {}).bind_setup(move |view, ctx| {
            ctx.create_effect(move |_, previous: Option<RichText>| {
                let content = text.read();
                if previous.as_ref() != Some(&content) {
                    let mut node = view.borrow_mut();
                    node.text = content.text().to_owned();
                    node.rich_text = Some(content.clone());
                    node.layout_invalidations += 1;
                }
                content
            });
        }))
    }
}

impl Label for MockLabel {
    fn new(text: impl Signal<Value = String> + 'static) -> Self {
        Self(Self::base(move |v, _| v.borrow_mut().text = text.read()))
    }

    fn color(self, color: impl Signal<Value = Color> + 'static) -> Self {
        Self(self.0.bind_keyed("color", move |view, ctx| {
            ctx.create_effect(move |_, _| {
                view.borrow_mut().color = Some(color.read());
            });
        }))
    }

    fn max_lines(self, lines: impl Signal<Value = Option<usize>> + 'static) -> Self {
        Self(self.0.bind_setup(move |_, ctx| {
            ctx.create_effect(move |_, _| {
                let _ = lines.read();
            });
        }))
    }

    fn font_size(self, size: impl Signal<Value = f64> + 'static) -> Self {
        Self(self.0.bind_keyed("font_size", move |view, ctx| {
            ctx.create_effect(move |_, prev: Option<f64>| {
                let next = size.read();
                if prev != Some(next) {
                    let mut node = view.borrow_mut();
                    node.font_size = Some(next);
                    node.layout_invalidations += 1;
                }
                next
            });
        }))
    }

    fn font_weight(self, weight: impl Signal<Value = FontWeight> + 'static) -> Self {
        Self(self.0.bind_keyed("font_weight", move |view, ctx| {
            ctx.create_effect(move |_, prev: Option<FontWeight>| {
                let next = weight.read();
                if prev != Some(next) {
                    let mut node = view.borrow_mut();
                    node.font_weight = Some(next);
                    node.layout_invalidations += 1;
                }
                next
            });
        }))
    }

    fn font_family(self, family: impl Signal<Value = FontFamily> + 'static) -> Self {
        Self(self.0.bind_keyed("font_family", move |view, ctx| {
            ctx.create_effect(move |_, prev: Option<FontFamily>| {
                let next = family.read();
                if prev != Some(next) {
                    let mut node = view.borrow_mut();
                    node.font_family = Some(next);
                    node.layout_invalidations += 1;
                }
                next
            });
        }))
    }

    fn alignment(self, alignment: impl Signal<Value = TextAlignment> + 'static) -> Self {
        Self(self.0.bind_setup(move |_, ctx| {
            ctx.create_effect(move |_, _| {
                let _ = alignment.read();
            });
        }))
    }

    fn selectable(self, selectable: impl Signal<Value = bool> + 'static) -> Self {
        Self(self.0.bind_keyed("selectable", move |view, ctx| {
            ctx.create_effect(move |_, _| {
                view.borrow_mut().selectable = selectable.read();
            });
        }))
    }
}

pub struct MockButton {
    view: NativeView<MockView, MockView>,
    role: ButtonRole,
    accent: Option<Box<dyn Signal<Value = Color>>>,
}

impl WithModifier for MockButton {
    fn modifier(mut self, modifier: Modifier) -> Self {
        self.view = self.view.modifier(modifier);
        self
    }
}

impl Component for MockButton {
    fn setup(self: Box<Self>, ctx: &mut SetupContext) {
        let Self { view, role, accent } = *self;
        let view = view.setup_in_component(ctx);
        view.borrow_mut().button_role = role;
        if role == ButtonRole::Primary {
            if let Some(accent) = accent {
                let view = view.clone();
                ctx.create_effect(move |_, _| {
                    view.borrow_mut().button_accent = Some(accent.read());
                });
            } else if let Some(theme) = crate::widgets::use_theme(ctx) {
                let view = view.clone();
                ctx.create_effect(move |_, _| {
                    view.borrow_mut().button_accent = Some(theme.read().colors.accent);
                });
            }
        }
    }
}

impl Button for MockButton {
    fn new(title: impl Signal<Value = String> + 'static, on_click: impl Fn() + 'static) -> Self {
        let on_click: Rc<dyn Fn()> = Rc::new(on_click);
        Self {
            view: NativeView::from_parts(
                move |_| {
                    let view = MockView::new(MockKind::Button);
                    view.borrow_mut().on_press = Some(on_click);
                    view
                },
                |v| v,
                move |v, _| {
                    let next = title.read();
                    let mut node = v.borrow_mut();
                    if node.text != next {
                        node.text = next;
                        node.layout_invalidations += 1;
                    }
                },
                Modifier::default(),
                &VIEW_REGISTRY_KEY,
            ),
            role: ButtonRole::Default,
            accent: None,
        }
    }

    fn icon(mut self, asset: impl Signal<Value = VectorAsset> + 'static) -> Self {
        self.view = self.view.bind_setup(move |view, ctx| {
            ctx.create_effect(move |_, previous: Option<VectorAsset>| {
                let value = asset.read();
                if previous != Some(value) {
                    let mut node = view.borrow_mut();
                    node.vector_asset = Some(value);
                    node.layout_invalidations += 1;
                }
                value
            });
        });
        self
    }

    fn enabled(mut self, value: impl Signal<Value = bool> + 'static) -> Self {
        self.view = self.view.bind_setup(move |view, ctx| {
            ctx.create_effect(move |_, _| {
                view.borrow_mut().enabled = value.read();
            });
        });
        self
    }

    fn role(mut self, role: ButtonRole) -> Self {
        self.role = role;
        self
    }

    fn accent(mut self, color: impl Signal<Value = Color> + 'static) -> Self {
        self.accent = Some(Box::new(color));
        self
    }
}

pub type MockPressable = NativePressable<MockView, MockView>;

impl Pressable for MockPressable {
    fn new<C: Component + 'static>(
        content: impl FnOnce(&mut SetupContext) -> C + 'static,
        on_press: impl Fn() + 'static,
    ) -> Self {
        NativePressable::with_handler(on_press, |on_press| {
            NativeView::from_parts(
                move |ctx| {
                    let view = MockView::new(MockKind::Pressable);
                    view.borrow_mut().on_press = Some(Rc::from(on_press));
                    let host = HostedView::new(
                        &ctx.scope(),
                        ctx.component_id(),
                        &VIEW_REGISTRY_KEY,
                        |ctx| {
                            let c = content(ctx);
                            ctx.boxed_child(row_content::<MockFlex>(Box::new(c)));
                        },
                    );
                    if let Some(child) = host.view() {
                        view.insert_child(&ctx.scope(), ctx.component_id(), child);
                    }
                    ctx.on_cleanup(move || drop(host));
                    view
                },
                |v| v,
                |_, _| {},
                Modifier::default(),
                &VIEW_REGISTRY_KEY,
            )
        })
    }

    fn enabled(self, enabled: impl Signal<Value = bool> + 'static) -> Self {
        self.bind_enabled(enabled, |view, enabled| view.borrow_mut().enabled = enabled)
    }

    fn selected(self, selected: impl Signal<Value = bool> + 'static) -> Self {
        self.bind_state("selected", selected, |view, selected| {
            view.borrow_mut().pressable_selected = selected;
        })
    }
}

pub type MockDivider = NativeDivider<MockView, MockView>;

impl Divider for MockDivider {
    fn new(orientation: DividerOrientation) -> Self {
        NativeDivider::from_view(
            NativeView::from_parts(
                |_| MockView::new(MockKind::Divider),
                |v| v,
                |_, _| {},
                Modifier::default(),
                &VIEW_REGISTRY_KEY,
            ),
            orientation,
        )
    }
}

mock_view_type!(MockCanvas);

impl Canvas for MockCanvas {
    fn new(draw: impl Fn(&mut dyn DrawContext, CanvasSize) + 'static) -> Self {
        let draw: Rc<dyn Fn(&mut dyn DrawContext, CanvasSize)> = Rc::new(draw);
        Self(
            NativeView::from_parts(
                |_| MockView::new(MockKind::Canvas),
                |v| v,
                |_, _| {},
                Modifier::default(),
                &VIEW_REGISTRY_KEY,
            )
            .bind_setup(move |view, ctx| {
                let weak = Rc::downgrade(&view.0);
                let tracker: Rc<FunctionTracker> = Rc::new(ctx.create_fn_tracking(move || {
                    if let Some(node) = weak.upgrade() {
                        node.borrow_mut().canvas_invalidations += 1;
                    }
                }));
                let draw = draw.clone();
                view.borrow_mut().canvas_draw = Some(Rc::new(move |size| {
                    let mut recorder = RecordingDrawContext::new();
                    tracker.run_tracking(|| draw(&mut recorder, size));
                    recorder.into_commands()
                }));
            }),
        )
    }
}

mock_view_type!(MockImage);

impl Image for MockImage {
    type NativeHandle = Vec<u8>;

    fn new<S: Into<String>>(
        image: impl Signal<Value = Self::NativeHandle> + 'static,
        desc: Option<impl Signal<Value = S> + 'static>,
    ) -> Self {
        let view = NativeView::from_parts(
            |_| MockView::new(MockKind::Image),
            |v| v,
            move |_, _| {
                let _ = image.read();
            },
            Modifier::default(),
            &VIEW_REGISTRY_KEY,
        );
        Self(if let Some(desc) = desc {
            view.bind_setup(move |view, ctx| {
                ctx.create_effect(move |_, _| {
                    view.borrow_mut().detail = desc.read().into();
                });
            })
        } else {
            view
        })
    }

    fn vector<S: Into<String>>(
        asset: impl Signal<Value = VectorAsset> + 'static,
        desc: Option<impl Signal<Value = S> + 'static>,
    ) -> Self {
        let view = NativeView::from_parts(
            |_| MockView::new(MockKind::Image),
            |v| v,
            |_, _| {},
            Modifier::default(),
            &VIEW_REGISTRY_KEY,
        )
        .bind_setup(move |view, ctx| {
            ctx.create_effect(move |_, _| {
                let value = asset.read();
                let mut node = view.borrow_mut();
                node.vector_asset = Some(value);
                node.layout_invalidations += 1;
            });
        });
        Self(if let Some(desc) = desc {
            view.bind_setup(move |view, ctx| {
                ctx.create_effect(move |_, _| {
                    view.borrow_mut().detail = desc.read().into();
                });
            })
        } else {
            view
        })
    }

    fn content_fit(self, fit: impl Signal<Value = ContentFit> + 'static) -> Self {
        Self(self.0.bind_setup(move |view, ctx| {
            ctx.create_effect(move |_, _| {
                view.borrow_mut().content_fit = Some(fit.read());
            });
        }))
    }

    fn tint(self, color: impl Signal<Value = Option<Color>> + 'static) -> Self {
        Self(self.0.bind_setup(move |view, ctx| {
            ctx.create_effect(move |_, _| {
                view.borrow_mut().tint = color.read();
            });
        }))
    }
}

mock_view_type!(MockProgressIndicator);

impl ProgressIndicator for MockProgressIndicator {
    fn new_bar(value: impl Signal<Value = usize> + 'static) -> Self {
        Self(NativeView::from_parts(
            |_| MockView::new(MockKind::ProgressIndicator),
            |v| v,
            move |v, _| v.borrow_mut().progress = Some(value.read()),
            Modifier::default(),
            &VIEW_REGISTRY_KEY,
        ))
    }

    fn new_spinner() -> Self {
        Self(NativeView::from_parts(
            |_| MockView::new(MockKind::ProgressIndicator),
            |v| v,
            |_, _| {},
            Modifier::default(),
            &VIEW_REGISTRY_KEY,
        ))
    }

    fn color(self, color: impl Signal<Value = Color> + 'static) -> Self {
        Self(self.0.bind_keyed("color", move |view, ctx| {
            ctx.create_effect(move |_, _| {
                view.borrow_mut().color = Some(color.read());
            });
        }))
    }
}

mock_view_type!(MockTextInput);

impl MockTextInput {
    fn input(kind: MockKind, editor: TextEditor) -> Self {
        Self(
            NativeView::from_parts(
                move |_| {
                    let view = MockView::new(kind);
                    view.borrow_mut().editor = Some(editor);
                    view
                },
                |v| v,
                |_, _| {},
                Modifier::default(),
                &VIEW_REGISTRY_KEY,
            )
            .bind_theme_default("color", |view, ctx, theme| {
                ctx.create_effect(move |_, _| {
                    view.borrow_mut().color = Some(theme.read().colors.text_primary);
                });
            })
            .bind_theme_default("placeholder_color", |view, ctx, theme| {
                ctx.create_effect(move |_, _| {
                    view.borrow_mut().placeholder_color = Some(theme.read().colors.text_secondary);
                });
            }),
        )
    }
}

impl TextInput for MockTextInput {
    fn new(editor: TextEditor) -> Self {
        Self::input(MockKind::TextInput, editor)
    }

    fn font_size(self, size: impl Signal<Value = f64> + 'static) -> Self {
        Self(self.0.bind_setup(move |view, ctx| {
            ctx.create_effect(move |_, _| {
                view.borrow_mut().font_size = Some(size.read());
            });
        }))
    }

    fn font_family(self, family: impl Signal<Value = FontFamily> + 'static) -> Self {
        Self(self.0.bind_keyed("font_family", move |view, ctx| {
            ctx.create_effect(move |_, prev: Option<FontFamily>| {
                let next = family.read();
                if prev != Some(next) {
                    let mut node = view.borrow_mut();
                    node.font_family = Some(next);
                    node.layout_invalidations += 1;
                }
                next
            });
        }))
    }

    fn color(self, color: impl Signal<Value = Color> + 'static) -> Self {
        Self(self.0.bind_keyed("color", move |view, ctx| {
            ctx.create_effect(move |_, _| {
                view.borrow_mut().color = Some(color.read());
            });
        }))
    }

    fn placeholder_color(self, color: impl Signal<Value = Color> + 'static) -> Self {
        Self(self.0.bind_keyed("placeholder_color", move |view, ctx| {
            ctx.create_effect(move |_, _| {
                view.borrow_mut().placeholder_color = Some(color.read());
            });
        }))
    }

    fn placeholder(self, placeholder: impl Signal<Value = String> + 'static) -> Self {
        Self(self.0.bind_setup(move |view, ctx| {
            ctx.create_effect(move |_, _| {
                view.borrow_mut().detail = placeholder.read();
            });
        }))
    }

    fn focus(self, focus: FocusHandle) -> Self {
        Self(self.0.bind_setup(move |view, ctx| {
            let target = view.clone();
            if let Some(report) = focus.bind(ctx, move |focused| {
                let mut node = target.borrow_mut();
                node.focused = focused && node.enabled && node.visible;
                if let Some(report) = &node.report_focus {
                    report(node.focused);
                }
            }) {
                let mut node = view.borrow_mut();
                report(node.focused);
                node.report_focus = Some(Rc::new(report));
            }
        }))
    }

    fn enabled(self, enabled: impl Signal<Value = bool> + 'static) -> Self {
        Self(self.0.bind_setup(move |view, ctx| {
            ctx.create_effect(move |_, _| {
                let mut node = view.borrow_mut();
                node.enabled = enabled.read();
                if !node.enabled && node.focused {
                    node.focused = false;
                    if let Some(report) = &node.report_focus {
                        report(false);
                    }
                }
            });
        }))
    }

    fn read_only(self, read_only: impl Signal<Value = bool> + 'static) -> Self {
        Self(self.0.bind_setup(move |view, ctx| {
            ctx.create_effect(move |_, _| {
                view.borrow_mut().read_only = read_only.read();
            });
        }))
    }

    fn single_line(self, _single_line: bool) -> Self {
        self
    }

    fn return_key(self, _key: ReturnKey, on_submit: impl Fn() + 'static) -> Self {
        let on_submit: Rc<dyn Fn()> = Rc::new(on_submit);
        Self(self.0.bind_setup(move |view, _| {
            view.borrow_mut().on_submit = Some(on_submit);
        }))
    }
}

pub struct MockSecureInput(MockTextInput);

impl WithModifier for MockSecureInput {
    fn modifier(self, modifier: Modifier) -> Self {
        Self(self.0.modifier(modifier))
    }
}

impl Component for MockSecureInput {
    fn setup(self: Box<Self>, ctx: &mut SetupContext) {
        Box::new(self.0).setup(ctx);
    }
}

impl SecureInput for MockSecureInput {
    fn new(editor: TextEditor) -> Self {
        Self(MockTextInput::input(MockKind::SecureInput, editor))
    }

    fn focus(self, focus: FocusHandle) -> Self {
        Self(self.0.focus(focus))
    }

    fn return_key(self, key: ReturnKey, on_submit: impl Fn() + 'static) -> Self {
        Self(self.0.return_key(key, on_submit))
    }

    fn enabled(self, enabled: impl Signal<Value = bool> + 'static) -> Self {
        Self(self.0.enabled(enabled))
    }

    fn color(self, color: impl Signal<Value = Color> + 'static) -> Self {
        Self(self.0.color(color))
    }

    fn placeholder_color(self, color: impl Signal<Value = Color> + 'static) -> Self {
        Self(self.0.placeholder_color(color))
    }

    fn revealed(self, revealed: impl Signal<Value = bool> + 'static) -> Self {
        Self(MockTextInput(self.0.0.bind_setup(move |view, ctx| {
            ctx.create_effect(move |_, _| {
                view.borrow_mut().revealed = revealed.read();
            });
        })))
    }

    fn placeholder(self, placeholder: impl Signal<Value = String> + 'static) -> Self {
        Self(self.0.placeholder(placeholder))
    }

    fn font_family(self, family: impl Signal<Value = FontFamily> + 'static) -> Self {
        Self(self.0.font_family(family))
    }
}

mock_view_type!(MockSlider);

impl Slider for MockSlider {
    fn new(
        value: impl Signal<Value = usize> + 'static,
        range: impl Signal<Value = Range<usize>> + 'static,
        on_change: impl Fn(usize) + 'static,
    ) -> Self {
        let on_change: Rc<dyn Fn(usize)> = Rc::new(on_change);
        Self(
            NativeView::from_parts(
                move |_| {
                    let view = MockView::new(MockKind::Slider);
                    view.borrow_mut().on_slide = Some(on_change);
                    view
                },
                |v| v,
                move |v, _| {
                    let _ = range.read();
                    v.borrow_mut().slider_value = Some(value.read());
                },
                Modifier::default(),
                &VIEW_REGISTRY_KEY,
            )
            .bind_theme_default("accent", |view, ctx, theme| {
                ctx.create_effect(move |_, _| {
                    view.borrow_mut().accent = Some(theme.read().colors.accent);
                });
            }),
        )
    }

    fn accent(self, color: impl Signal<Value = Color> + 'static) -> Self {
        Self(self.0.bind_keyed("accent", move |view, ctx| {
            ctx.create_effect(move |_, _| {
                view.borrow_mut().accent = Some(color.read());
            });
        }))
    }
}

mock_view_type!(MockToggle);

impl Toggle for MockToggle {
    fn new(
        checked: impl Signal<Value = bool> + 'static,
        on_change: impl Fn(bool) + 'static,
    ) -> Self {
        let on_change: Rc<dyn Fn(bool)> = Rc::new(on_change);
        Self(
            NativeView::from_parts(
                move |_| {
                    let view = MockView::new(MockKind::Toggle);
                    view.borrow_mut().on_toggle = Some(on_change);
                    view
                },
                |v| v,
                move |v, _| v.borrow_mut().checked = Some(checked.read()),
                Modifier::default(),
                &VIEW_REGISTRY_KEY,
            )
            .bind_theme_default("accent", |view, ctx, theme| {
                ctx.create_effect(move |_, _| {
                    view.borrow_mut().accent = Some(theme.read().colors.accent);
                });
            }),
        )
    }

    fn enabled(self, enabled: impl Signal<Value = bool> + 'static) -> Self {
        Self(self.0.bind_setup(move |view, ctx| {
            ctx.create_effect(move |_, _| {
                view.borrow_mut().enabled = enabled.read();
            });
        }))
    }

    fn accent(self, color: impl Signal<Value = Color> + 'static) -> Self {
        Self(self.0.bind_keyed("accent", move |view, ctx| {
            ctx.create_effect(move |_, _| {
                view.borrow_mut().accent = Some(color.read());
            });
        }))
    }
}

mock_view_type!(MockPicker);

impl Picker for MockPicker {
    fn new(
        options: impl Signal<Value = Vec<String>> + 'static,
        selected: impl Signal<Value = Option<usize>> + 'static,
        on_select: impl Fn(usize) + 'static,
    ) -> Self {
        let on_select: Rc<dyn Fn(usize)> = Rc::new(on_select);
        Self(NativeView::from_parts(
            move |_| {
                let view = MockView::new(MockKind::Picker);
                view.borrow_mut().on_select = Some(on_select);
                view
            },
            |v| v,
            move |v, _| {
                let mut node = v.borrow_mut();
                node.options = options.read();
                node.selected = selected.read();
            },
            Modifier::default(),
            &VIEW_REGISTRY_KEY,
        ))
    }
}

pub struct MockScrollView {
    content: Box<dyn FnOnce(&mut SetupContext) -> BoxedComponent>,
    modifier: Modifier,
}

impl WithModifier for MockScrollView {
    fn modifier(mut self, modifier: Modifier) -> Self {
        self.modifier = modifier;
        self
    }
}

impl ScrollView for MockScrollView {
    fn new<C: Component + 'static>(
        _direction: ScrollDirection,
        content: impl FnOnce(&mut SetupContext) -> C + 'static,
    ) -> Self {
        Self {
            content: Box::new(move |ctx| Box::new(content(ctx))),
            modifier: Modifier::default(),
        }
    }
}

impl Component for MockScrollView {
    fn setup(self: Box<Self>, ctx: &mut SetupContext) {
        let Self { content, modifier } = *self;
        NativeView::from_parts(
            move |ctx| {
                let view = MockView::new(MockKind::ScrollView);
                let host = HostedView::new(
                    &ctx.scope(),
                    ctx.component_id(),
                    &VIEW_REGISTRY_KEY,
                    |ctx| {
                        let c = content(ctx);
                        ctx.boxed_child(row_content::<MockFlex>(c));
                    },
                );
                if let Some(child) = host.view() {
                    view.insert_child(&ctx.scope(), ctx.component_id(), child);
                }
                ctx.on_cleanup(move || drop(host));
                view
            },
            |v| v,
            |_, _| {},
            modifier,
            &VIEW_REGISTRY_KEY,
        )
        .setup_in_component(ctx);
    }
}

pub struct MockStack {
    children: Vec<BoxedComponent>,
    modifier: Modifier,
    bounds: Option<StoredSignal<Option<ContentBounds>>>,
}

impl WithModifier for MockStack {
    fn modifier(mut self, modifier: Modifier) -> Self {
        self.modifier = modifier;
        self
    }
}

impl Stack for MockStack {
    fn new() -> Self {
        Self {
            children: Vec::new(),
            modifier: Modifier::default(),
            bounds: None,
        }
    }

    fn alignment(self, _alignment: impl Signal<Value = Alignment> + 'static) -> Self {
        self
    }

    fn child(mut self, child: impl Component + 'static) -> Self {
        self.children.push(Box::new(child));
        self
    }

    fn surface_style(self, _style: impl Signal<Value = SurfaceStyle> + 'static) -> Self {
        self
    }
}

impl StackWithBounds for MockStack {
    fn with_bounds_signal(mut self, signal: StoredSignal<Option<ContentBounds>>) -> Self {
        self.bounds = Some(signal);
        self
    }
}

impl Component for MockStack {
    fn setup(self: Box<Self>, ctx: &mut SetupContext) {
        let Self {
            children,
            mut modifier,
            bounds,
        } = *self;
        let padding = StackPadding::take_from(&mut modifier);
        let view = NativeView::from_parts(
            move |ctx| {
                let view = MockView::new(MockKind::Stack);
                view.borrow_mut().box_bounds =
                    bounds.map(|signal| (PendingBounds::new(ctx, signal), padding));
                view
            },
            |v| v,
            |_, _| {},
            modifier,
            &VIEW_REGISTRY_KEY,
        )
        .setup_in_component(ctx);
        let registry: Rc<dyn NativeViewRegistry<MockView>> = Rc::new(MockRegistry {
            scope: ctx.scope(),
            parent: view,
        });
        for child in children {
            let registry = registry.clone();
            ctx.child(move |child_ctx: &mut SetupContext| {
                child_ctx.set_static_context(&VIEW_REGISTRY_KEY, registry);
                child_ctx.boxed_child(child);
            });
        }
    }
}

pub type MockFlex = CommonFlex<MockView>;

impl Component for MockFlex {
    fn setup(self: Box<Self>, ctx: &mut SetupContext) {
        let Self {
            props,
            children,
            modifier,
            ..
        } = *self;
        let view = NativeView::from_parts(
            |_| MockView::new(MockKind::Flex),
            |v| v,
            move |_, _| {
                let _ = props.read();
            },
            modifier,
            &VIEW_REGISTRY_KEY,
        )
        .setup_in_component(ctx);
        let registry: Rc<dyn NativeViewRegistry<MockView>> = Rc::new(MockRegistry {
            scope: ctx.scope(),
            parent: view,
        });
        for child in children {
            let registry = registry.clone();
            ctx.child(move |child_ctx: &mut SetupContext| {
                child_ctx.set_static_context(&VIEW_REGISTRY_KEY, registry);
                child_ctx.boxed_child(child);
            });
        }
    }
}

pub type MockWindow = CommonWindow<MockView>;

impl crate::widgets::HostedWindow for MockWindow {}

impl crate::widgets::DesktopWindow for MockWindow {}

impl crate::widgets::WindowIconSupport for MockWindow {
    fn supports_window_icon() -> bool {
        true
    }
}

type ActiveWindow = Rc<RefCell<Option<std::rc::Weak<RefCell<MockNode>>>>>;
static ACTIVE_WINDOW: ContextKey<ActiveWindow> = ContextKey::new();

fn activate_window(active: &ActiveWindow, view: &MockView) {
    let previous = active.replace(Some(Rc::downgrade(&view.0)));
    if let Some(previous) = previous.and_then(|weak| weak.upgrade())
        && !Rc::ptr_eq(&previous, &view.0)
    {
        let mut node = previous.borrow_mut();
        node.focused = false;
        if let Some(report) = &node.report_focus {
            report(false);
        }
    }
    let mut node = view.borrow_mut();
    node.focused = true;
    if let Some(report) = &node.report_focus {
        report(true);
    }
}

impl Component for MockWindow {
    fn setup(self: Box<Self>, ctx: &mut SetupContext) {
        let Self {
            title,
            child,
            initial_size: (initial_width, initial_height),
            on_close_request,
            mut desktop,
            on_input,
            color_scheme_override,
            ..
        } = *self;
        let seeded = ContentBounds::sanitized(initial_width, initial_height);
        if let Some(bounds) = ctx.use_context(&MOCK_BOUNDS_SIGNAL) {
            let signal = bounds.read();
            if signal.read() == ContentBounds::ZERO && seeded != ContentBounds::ZERO {
                signal.update_if_changes(seeded);
            }
        } else {
            ctx.provide_context(&CONTENT_BOUNDS, seeded);
        }
        let host_scheme = ctx.use_context(&COLOR_SCHEME);
        let scheme_override: Option<Rc<dyn Signal<Value = Option<ColorScheme>>>> =
            color_scheme_override.map(Rc::from);
        if let Some(scheme_override) = scheme_override.clone() {
            let host_for_ctx = host_scheme.clone();
            ctx.set_context(&COLOR_SCHEME, move || {
                scheme_override.read().unwrap_or_else(|| {
                    host_for_ctx
                        .as_ref()
                        .map(Signal::read)
                        .unwrap_or(ColorScheme::Light)
                })
            });
        }
        let menu_bar_stack: MockMenuBarStack = Rc::new(RefCell::new(Vec::new()));
        let stack_for_node = menu_bar_stack.clone();
        let view = NativeView::from_parts(
            move |_| {
                let view = MockView::new(MockKind::Window);
                {
                    let mut node = view.borrow_mut();
                    node.on_close_request = on_close_request;
                    node.on_input = on_input;
                    node.menu_bar_stack = Some(stack_for_node);
                }
                view
            },
            |v| v,
            move |v, _| v.borrow_mut().text = title.read(),
            Modifier::default(),
            &VIEW_REGISTRY_KEY,
        )
        .setup_in_component(ctx);
        desktop.bind_min_size(ctx, {
            let view = view.clone();
            move |size| view.borrow_mut().window_min_size = size
        });
        desktop.bind_icon(ctx, {
            let view = view.clone();
            move |icon| view.borrow_mut().window_icon = icon
        });
        if let Some(active) = ctx.use_context(&ACTIVE_WINDOW).map(|signal| signal.read()) {
            let report = desktop.bind_focus(ctx, {
                let view = view.clone();
                let active = active.clone();
                move || activate_window(&active, &view)
            });
            view.borrow_mut().report_focus = report;
            activate_window(&active, &view);
            ctx.on_cleanup({
                let view = view.clone();
                move || {
                    let mut node = view.borrow_mut();
                    if node.focused {
                        active.take();
                    }
                    node.focused = false;
                    node.report_focus = None;
                }
            });
        }
        if let Some(scheme_override) = scheme_override {
            let view = view.clone();
            ctx.create_effect(move |_, _| {
                view.borrow_mut().color_scheme_override = scheme_override.read();
            });
        }
        let toast = provide_toast(ctx);
        ctx.child(ToastHost::<MockPlatform>::new(toast));
        let registry: Rc<dyn NativeViewRegistry<MockView>> = Rc::new(MockRegistry {
            scope: ctx.scope(),
            parent: view,
        });
        ctx.set_static_context(&WINDOW_MENU_BAR_STACK, menu_bar_stack);
        ctx.set_static_context(&VIEW_REGISTRY_KEY, registry);
        ctx.boxed_child(child);
    }
}

pub struct MockList {
    mount: Box<dyn FnOnce(&mut SetupContext, MockView, Option<ListState>)>,
    modifier: Modifier,
    state: Option<ListState>,
}

impl WithModifier for MockList {
    fn modifier(mut self, modifier: Modifier) -> Self {
        self.modifier = modifier;
        self
    }
}

impl List for MockList {
    fn new_with_comparator<L, I, C, Comp>(
        list_data: impl Signal<Value = L> + 'static,
        component_factory: impl FnMut(ReadStoredSignal<I>) -> C + 'static,
        _list_comparator: Comp,
    ) -> Self
    where
        L: ListData<I> + 'static,
        C: Component + 'static,
        I: Clone + 'static,
        Comp: ListComparator<I> + 'static,
    {
        let factory = row_factory(component_factory);
        Self {
            mount: Box::new(move |ctx, container, state| {
                let parent = ctx.component_id();
                let scroll = state.and_then(|s| s.bind(ctx));
                let item_count = Rc::new(std::cell::Cell::new(0usize));
                let current_first = Rc::new(std::cell::Cell::new(0usize));
                let current_offset = Rc::new(std::cell::Cell::new(0.0f32));
                let report_position = {
                    let scroll = scroll.clone();
                    let current_first = current_first.clone();
                    let current_offset = current_offset.clone();
                    move |count: usize, start: usize, offset: f32| {
                        let clamped = if count == 0 { 0 } else { start.min(count - 1) };
                        current_first.set(clamped);
                        current_offset.set(if count == 0 { 0.0 } else { offset });
                        if let Some(scroll) = &scroll {
                            let range = if count == 0 { 0..0 } else { clamped..count };
                            scroll.report(
                                count,
                                range,
                                if count == 0 { 0.0 } else { offset },
                                false,
                                clamped > 0,
                                count > clamped + 1,
                            );
                        }
                    }
                };
                if let Some(scroll) = scroll.clone() {
                    let item_count = item_count.clone();
                    let report_position = report_position.clone();
                    ctx.create_effect(move |_, _| {
                        scroll.watch();
                        let count = item_count.get();
                        if let Some(req) = scroll.take_request(count) {
                            report_position(count, req.index, req.offset);
                        }
                    });
                }
                let mut rows: Vec<ListRow<MockView, I>> = Vec::new();
                ctx.create_effect(move |scope, _| {
                    let items = ListItems::new(list_data.read());
                    let count = items.count();
                    item_count.set(count);
                    rows.clear();
                    container.borrow_mut().children.clear();
                    for idx in 0..count {
                        if let Some(item) = items.get(idx) {
                            let row = ListRow::new(
                                scope,
                                parent,
                                &VIEW_REGISTRY_KEY,
                                item.clone(),
                                |sig| (factory.borrow_mut())(sig),
                            );
                            if let Some(view) = row.view() {
                                container.borrow_mut().children.push((parent, view));
                            }
                            rows.push(row);
                        }
                    }
                    if let Some(scroll) = &scroll {
                        if let Some(req) = scroll.take_request(count) {
                            report_position(count, req.index, req.offset);
                        } else {
                            report_position(count, current_first.get(), current_offset.get());
                        }
                    }
                });
            }),
            modifier: Modifier::default(),
            state: None,
        }
    }

    fn orientation(self, _orientation: ListOrientation) -> Self {
        self
    }

    fn state(mut self, state: ListState) -> Self {
        self.state = Some(state);
        self
    }
}

impl Component for MockList {
    fn setup(self: Box<Self>, ctx: &mut SetupContext) {
        let Self {
            mount,
            modifier,
            state,
        } = *self;
        let view = NativeView::from_parts(
            |_| MockView::new(MockKind::List),
            |v| v,
            |_, _| {},
            modifier,
            &VIEW_REGISTRY_KEY,
        )
        .setup_in_component(ctx);
        mount(ctx, view, state);
    }
}

impl NavigationPlatform for MockPlatform {
    fn mount_navigation<R: 'static>(ctx: &mut SetupContext, navigation: NavigationStack<Self, R>) {
        let modifier = navigation.view_modifier();
        let shows_bar = navigation.shows_navigation_bar();
        let state = navigation.state.clone();
        NativeView::from_parts(
            move |ctx| {
                let container = MockView::new(MockKind::NavigationStack);
                let parent = ctx.component_id();
                let bind_action = |route_ctx: &SetupContext, action: NavBarAction| -> MockView {
                    let button = MockView::new(MockKind::Button);
                    {
                        let button = button.clone();
                        let title = action.title.clone();
                        route_ctx.create_effect(move |_, _| {
                            button.borrow_mut().text = title.read();
                        });
                    }
                    {
                        let button = button.clone();
                        let enabled = action.enabled.clone();
                        route_ctx.create_effect(move |_, _| {
                            button.borrow_mut().enabled = enabled.read();
                        });
                    }
                    {
                        let button = button.clone();
                        let action_for_a11y = action.clone();
                        route_ctx.create_effect(move |_, _| {
                            let label = action_for_a11y.resolved_accessibility_label();
                            button.borrow_mut().accessibility =
                                Some(Accessibility::new().label(label));
                        });
                    }
                    if let Some(icon) = action.icon.clone() {
                        let button = button.clone();
                        route_ctx.create_effect(move |_, _| {
                            button.borrow_mut().vector_asset = Some(icon.read());
                        });
                    }
                    button.borrow_mut().on_press = Some(Rc::new(move || action.invoke()));
                    button
                };
                bind_routes(
                    ctx,
                    navigation,
                    |ctx, content| {
                        ctx.boxed_child(content);
                    },
                    {
                        let container = container.clone();
                        let state = state.clone();
                        move |route_ctx, _, depth, options, view| {
                            let wrapper = MockView::new(MockKind::Flex);
                            wrapper.borrow_mut().visible = false;
                            let route_id = route_ctx.component_id();
                            let title_node = MockView::new(MockKind::Label);
                            {
                                let title_node = title_node.clone();
                                let wrapper_for_title = wrapper.clone();
                                let container_for_title = container.clone();
                                let title = options.title.clone();
                                route_ctx.create_effect(move |_, _| {
                                    let text = title.read();
                                    title_node.borrow_mut().text = text.clone();
                                    if wrapper_for_title.borrow().visible {
                                        container_for_title.borrow_mut().text = text;
                                    }
                                });
                            }
                            if shows_bar {
                                if depth > 0 {
                                    let back = MockView::new(MockKind::Button);
                                    back.borrow_mut().text = "Back".into();
                                    back.borrow_mut().accessibility =
                                        Some(Accessibility::new().label("Back"));
                                    let state = state.clone();
                                    back.borrow_mut().on_press = Some(Rc::new(move || {
                                        state.pop();
                                    }));
                                    wrapper.borrow_mut().children.push((route_id, back));
                                }
                                for action in options.leading {
                                    let btn = bind_action(route_ctx, action);
                                    wrapper.borrow_mut().children.push((route_id, btn));
                                }
                                wrapper
                                    .borrow_mut()
                                    .children
                                    .push((route_id, title_node.clone()));
                                for action in options.trailing {
                                    let btn = bind_action(route_ctx, action);
                                    wrapper.borrow_mut().children.push((route_id, btn));
                                }
                            }
                            wrapper.borrow_mut().children.push((route_id, view));
                            container
                                .borrow_mut()
                                .children
                                .push((parent, wrapper.clone()));
                            (wrapper, title_node)
                        }
                    },
                    {
                        let container = container.clone();
                        move |pages, removed| {
                            for (_, (wrapper, _)) in removed {
                                container.remove_child(parent, wrapper);
                            }
                            let visible = pages.len().saturating_sub(1);
                            for (index, (_, (wrapper, title_node))) in pages.iter().enumerate() {
                                let is_top = index == visible;
                                wrapper.borrow_mut().visible = is_top;
                                if is_top {
                                    container.borrow_mut().text = title_node.borrow().text.clone();
                                }
                            }
                        }
                    },
                );
                container
            },
            |v| v,
            |_, _| {},
            modifier,
            &VIEW_REGISTRY_KEY,
        )
        .setup_in_component(ctx);
    }
}

impl DrawerPlatform for MockPlatform {
    fn mount_drawer(ctx: &mut SetupContext, drawer: NavigationDrawer<Self>) {
        let modifier = drawer.view_modifier();
        let open = drawer.open;
        let width = drawer.drawer_width;
        let content = drawer.content;
        let drawer_content = drawer.drawer;
        NativeView::from_parts(
            move |ctx| {
                let container = MockView::new(MockKind::NavigationDrawer);
                container.borrow_mut().drawer_width = Some(width);
                let (content_host, drawer_host) =
                    mount_drawer_panes::<Self>(ctx, content, drawer_content);
                let content_view = content_host
                    .view()
                    .expect("drawer content Flex must register a root view");
                let drawer_view = drawer_host
                    .view()
                    .expect("drawer pane Flex must register a root view");
                let parent = ctx.component_id();
                container
                    .borrow_mut()
                    .children
                    .push((parent, content_view.clone()));
                container
                    .borrow_mut()
                    .children
                    .push((parent, drawer_view.clone()));
                let open_for_dismiss = open.clone();
                container.borrow_mut().dismiss_drawer = Some(Rc::new(move || {
                    open_for_dismiss.update_if_changes(false);
                }));
                ctx.on_cleanup(move || {
                    drop(drawer_host);
                    drop(content_host);
                });
                {
                    let container = container.clone();
                    let content_view = content_view.clone();
                    let drawer_view = drawer_view.clone();
                    ctx.create_effect(move |_, _| {
                        let is_open = open.read();
                        container.borrow_mut().drawer_open = is_open;
                        drawer_view.borrow_mut().visible = is_open;
                        // Isolate background content while the modal drawer is open.
                        content_view.borrow_mut().visible = !is_open;
                    });
                }
                container
            },
            |v| v,
            |_, _| {},
            modifier,
            &VIEW_REGISTRY_KEY,
        )
        .setup_in_component(ctx);
    }
}

impl TabPlatform for MockPlatform {
    fn mount_tabs(ctx: &mut SetupContext, tabs: TabView<Self>) {
        let modifier = tabs.view_modifier();
        NativeView::from_parts(
            move |ctx| {
                let container = MockView::new(MockKind::TabView);
                let selected = tabs.selected.clone();
                container.borrow_mut().on_select = Some(Rc::new(move |index| {
                    selected.update_if_changes(index);
                }));
                let pages: Rc<RefCell<Vec<MockView>>> = Rc::new(RefCell::new(Vec::new()));
                let parent = ctx.component_id();
                bind_tabs(
                    ctx,
                    tabs,
                    |ctx, content| {
                        ctx.boxed_child(content);
                    },
                    {
                        let container = container.clone();
                        let pages = pages.clone();
                        move |title, view| {
                            view.borrow_mut().visible = false;
                            container.borrow_mut().options.push(title);
                            container.borrow_mut().children.push((parent, view.clone()));
                            pages.borrow_mut().push(view);
                        }
                    },
                    {
                        let container = container.clone();
                        move |index| {
                            container.borrow_mut().selected = Some(index);
                            for (i, page) in pages.borrow().iter().enumerate() {
                                page.borrow_mut().visible = i == index;
                            }
                        }
                    },
                );
                container
            },
            |v| v,
            |_, _| {},
            modifier,
            &VIEW_REGISTRY_KEY,
        )
        .setup_in_component(ctx);
    }
}

impl AlertPlatform for MockPlatform {
    fn mount_alert(ctx: &mut SetupContext, alert: Alert<Self>) {
        let Some(overlay_root) = ctx.use_context(&OVERLAY_ROOT_KEY).map(|s| s.read()) else {
            return;
        };
        let component = ctx.component_id();
        let open = alert.open.clone();
        let actions = alert.resolved_actions();
        let title = alert.title;
        let message = alert.message;
        let node = MockView::new(MockKind::Alert);
        node.borrow_mut().visible = false;
        node.borrow_mut().alert_actions = actions;
        node.borrow_mut().alert_open = Some(open.clone());
        overlay_root
            .borrow_mut()
            .children
            .push((component, node.clone()));

        ctx.on_cleanup({
            let overlay_root = overlay_root.clone();
            let node = node.clone();
            move || overlay_root.remove_child(component, &node)
        });

        ctx.create_effect(move |_, _| {
            let is_open = open.read();
            let mut n = node.borrow_mut();
            n.visible = is_open;
            if is_open {
                n.text = title.read();
                n.detail = message.read();
            }
        });
    }
}

impl ToastPlatform for MockPlatform {
    fn mount_toast_host(ctx: &mut SetupContext, host: ToastHost<Self>) {
        let Some(overlay_root) = ctx.use_context(&OVERLAY_ROOT_KEY).map(|s| s.read()) else {
            return;
        };
        let component = ctx.component_id();
        let controller = host.controller().clone();
        let current = controller.current();
        let node = MockView::new(MockKind::Toast);
        node.borrow_mut().visible = false;
        node.borrow_mut().toast_controller = Some(controller);
        overlay_root
            .borrow_mut()
            .children
            .push((component, node.clone()));

        ctx.on_cleanup({
            let overlay_root = overlay_root.clone();
            let node = node.clone();
            move || overlay_root.remove_child(component, &node)
        });

        ctx.create_effect(move |_, _| {
            let active = current.read();
            let mut n = node.borrow_mut();
            match active {
                Some(active) => {
                    n.visible = true;
                    n.toast_id = Some(active.id);
                    n.text = active.toast.message;
                    n.toast_action_label = active.toast.action.map(|a| a.label);
                }
                None => {
                    n.visible = false;
                    n.toast_id = None;
                    n.text.clear();
                    n.toast_action_label = None;
                }
            }
        });
    }
}

impl SheetPlatform for MockPlatform {
    fn mount_sheet(ctx: &mut SetupContext, sheet: Sheet<Self>) {
        let Some(overlay_root) = ctx.use_context(&OVERLAY_ROOT_KEY).map(|s| s.read()) else {
            return;
        };
        struct MockSheetHandle {
            overlay_root: MockView,
            component: ComponentId,
            sheet_node: MockView,
        }
        impl Drop for MockSheetHandle {
            fn drop(&mut self) {
                self.overlay_root
                    .remove_child(self.component, &self.sheet_node);
            }
        }
        let options = sheet.options();
        let component = ctx.component_id();
        let overlay_present = overlay_root.clone();
        bind_sheet(
            ctx,
            sheet,
            move |view, on_native_dismiss| {
                let sheet_node = MockView::new(MockKind::Sheet);
                sheet_node.borrow_mut().sheet_options = Some(options);
                sheet_node.borrow_mut().dismiss_sheet = Some(on_native_dismiss);
                sheet_node.borrow_mut().children.push((component, view));
                overlay_present
                    .borrow_mut()
                    .children
                    .push((component, sheet_node.clone()));
                MockSheetHandle {
                    overlay_root: overlay_present.clone(),
                    component,
                    sheet_node,
                }
            },
            move |handle| {
                drop(handle);
            },
        );
    }
}

impl ContextMenuPlatform for MockPlatform {
    fn mount_context_menu(ctx: &mut SetupContext, menu: ContextMenu<Self>) {
        let modifier = menu.view_modifier();
        let items = menu.items;
        let child = menu.child;
        NativeView::from_parts(
            move |ctx| {
                let view = MockView::new(MockKind::ContextMenu);
                view.borrow_mut().menu_items = items;
                let host = HostedView::new(
                    &ctx.scope(),
                    ctx.component_id(),
                    &VIEW_REGISTRY_KEY,
                    |ctx| {
                        ctx.boxed_child(row_content::<MockFlex>(child));
                    },
                );
                if let Some(child_view) = host.view() {
                    view.insert_child(&ctx.scope(), ctx.component_id(), child_view);
                }
                ctx.on_cleanup(move || drop(host));
                view
            },
            |v| v,
            |_, _| {},
            modifier,
            &VIEW_REGISTRY_KEY,
        )
        .setup_in_component(ctx);
    }
}

impl MenuBarPlatform for MockPlatform {
    fn mount_menu_bar(ctx: &mut SetupContext, menu_bar: MenuBar<Self>) {
        let stack = ctx
            .use_context(&WINDOW_MENU_BAR_STACK)
            .or_else(|| ctx.use_context(&APP_MENU_BAR_STACK))
            .map(|signal| signal.read());
        let Some(stack) = stack else {
            return;
        };
        let resolved = resolve_standard_menu_bar(&menu_bar.into_spec());
        let menus = resolved
            .into_iter()
            .map(|menu| mount_mock_menu(ctx, menu, false))
            .collect();
        let id = NEXT_MOCK_MENU_BAR_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        stack.borrow_mut().push((id, LiveMockMenuBar { menus }));
        ctx.on_cleanup(move || {
            stack.borrow_mut().retain(|(entry_id, _)| *entry_id != id);
        });
    }
}

impl SystemTrayPlatform for MockPlatform {
    fn mount_system_tray(ctx: &mut SetupContext, tray: SystemTray<Self>) {
        let Some(store) = ctx.use_context(&APP_TRAY_ITEMS).map(|s| s.read()) else {
            return;
        };
        let spec = tray.into_spec();
        let menu_on_left_click = spec.opens_menu_on_left_click();
        let icon = Rc::new(RefCell::new(TrayIcon::None));
        let title = Rc::new(RefCell::new(None));
        let tooltip = Rc::new(RefCell::new(None));
        let visible = Rc::new(RefCell::new(true));
        let dock_visibility = Rc::new(RefCell::new(DockVisibility::Always));

        {
            let icon_slot = icon.clone();
            let icon_sig = spec.icon.clone();
            ctx.create_effect(move |_, _| {
                *icon_slot.borrow_mut() = icon_sig.read();
            });
        }
        if let Some(title_sig) = spec.title.clone() {
            let title_slot = title.clone();
            ctx.create_effect(move |_, _| {
                *title_slot.borrow_mut() = Some(title_sig.read());
            });
        }
        if let Some(tooltip_sig) = spec.tooltip.clone() {
            let tooltip_slot = tooltip.clone();
            ctx.create_effect(move |_, _| {
                *tooltip_slot.borrow_mut() = Some(tooltip_sig.read());
            });
        }
        {
            let visible_slot = visible.clone();
            let visible_sig = spec.visible.clone();
            ctx.create_effect(move |_, _| {
                *visible_slot.borrow_mut() = visible_sig.read();
            });
        }
        {
            let dock_slot = dock_visibility.clone();
            let dock_sig = spec.dock_visibility.clone();
            ctx.create_effect(move |_, _| {
                *dock_slot.borrow_mut() = dock_sig.read();
            });
        }

        let menu_items = spec.menu_entries.map(|entries| {
            let normalized = normalize_tray_entries(entries, false);
            Rc::new(RefCell::new(mount_mock_entries(ctx, normalized, true)))
        });

        let id = NEXT_MOCK_TRAY_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let live = LiveMockTray {
            id: spec.id,
            icon,
            title,
            tooltip,
            visible,
            keep_alive: spec.keep_alive,
            dock_visibility,
            menu_on_left_click,
            menu_items,
            handlers: spec.handlers,
        };
        store.borrow_mut().push((id, live));
        ctx.on_cleanup(move || {
            store.borrow_mut().retain(|(entry_id, _)| *entry_id != id);
        });
    }

    fn quit_app() {
        MOCK_QUIT_COUNT.with(|c| c.set(c.get().saturating_add(1)));
    }
}

impl DesktopPlatform for MockPlatform {}

#[derive(Clone)]
struct MockInterApp {
    opened_urls: Rc<RefCell<Vec<String>>>,
    shared: Rc<RefCell<Vec<ShareContent>>>,
    open_url_result: Rc<RefCell<Result<bool, InterAppError>>>,
    share_result: Rc<RefCell<Result<ShareOutcome, InterAppError>>>,
}

impl Default for MockInterApp {
    fn default() -> Self {
        Self {
            opened_urls: Rc::new(RefCell::new(Vec::new())),
            shared: Rc::new(RefCell::new(Vec::new())),
            open_url_result: Rc::new(RefCell::new(Ok(true))),
            share_result: Rc::new(RefCell::new(Ok(ShareOutcome::Completed))),
        }
    }
}

impl InterAppBackend for MockInterApp {
    fn open_url(&self, url: String) -> InterAppTask<bool> {
        self.opened_urls.borrow_mut().push(url);
        let result = self.open_url_result.borrow().clone();
        Box::pin(async move { result })
    }

    fn share(&self, content: ShareContent) -> InterAppTask<ShareOutcome> {
        self.shared.borrow_mut().push(content);
        let result = self.share_result.borrow().clone();
        Box::pin(async move { result })
    }
}

/// Drives a reactive component tree mounted on [`MockPlatform`] synchronously
/// for unit tests.
pub struct TestHarness {
    scope: ReactiveScope,
    root_component: ComponentId,
    root_view: MockView,
    color_scheme: StoredSignal<ColorScheme>,
    locale: StoredSignal<String>,
    layout_direction: StoredSignal<LayoutDirection>,
    lifecycle: StoredSignal<AppLifecycle>,
    content_bounds: StoredSignal<ContentBounds>,
    shortcuts: Rc<ShortcutRegistry>,
    app_menu_bars: MockMenuBarStack,
    app_trays: MockTrayStore,
    permissions: MockPermissions,
    quit_baseline: std::cell::Cell<usize>,
    inter_app: MockInterApp,
    activation_sender: ActivationSender,
    notification_sender: Option<OpenSender>,
}

impl TestHarness {
    /// Mount a component tree without an app notification service.
    pub fn new(setup: impl FnOnce(&mut SetupContext)) -> Self {
        Self::mount(None, setup)
    }

    /// Install the app notification service before setup. Keep a clone of
    /// `notifications` to inspect operations and change results during the test.
    pub fn with_notifications(
        notifications: MockNotifications,
        setup: impl FnOnce(&mut SetupContext),
    ) -> Self {
        Self::mount(Some(notifications), setup)
    }

    fn mount(
        notifications: Option<MockNotifications>,
        setup: impl FnOnce(&mut SetupContext),
    ) -> Self {
        let scope = ReactiveScope::new();
        let root_view = MockView::new(MockKind::Root);
        let root_ctx = SetupContext::new_root(&scope);
        let root_component = root_ctx.component_id();
        let permissions = MockPermissions::install(&root_ctx);

        let color_scheme = root_ctx.provide_context(&COLOR_SCHEME, ColorScheme::Light);
        let locale = root_ctx.provide_context(&LOCALE, "en-US".to_string());
        let layout_direction = root_ctx.provide_context(&LAYOUT_DIRECTION, LayoutDirection::Ltr);
        let lifecycle = root_ctx.provide_context(&APP_LIFECYCLE, AppLifecycle::Active);
        let content_bounds = root_ctx.provide_context(&CONTENT_BOUNDS, ContentBounds::ZERO);
        let shortcuts = Rc::new(ShortcutRegistry::new());
        let app_menu_bars: MockMenuBarStack = Rc::new(RefCell::new(Vec::new()));
        let app_trays: MockTrayStore = Rc::new(RefCell::new(Vec::new()));
        let quit_baseline = std::cell::Cell::new(MOCK_QUIT_COUNT.with(|c| c.get()));
        let inter_app = MockInterApp::default();
        let activation_events = ActivationEvents::new();
        let activation_sender = activation_events.sender.clone();
        ExternalApps::install(&root_ctx, inter_app.clone(), activation_events);
        let notification_sender = notifications.map(|backend| {
            let events = OpenEvents::new();
            let sender = events.sender.clone();
            Notifications::install(&root_ctx, backend, events);
            sender
        });
        root_ctx.set_static_context(&SHORTCUT_REGISTRY, shortcuts.clone());
        root_ctx.set_static_context(&APP_MENU_BAR_STACK, app_menu_bars.clone());
        root_ctx.set_static_context(&APP_TRAY_ITEMS, app_trays.clone());
        root_ctx.set_static_context(&MOCK_BOUNDS_SIGNAL, content_bounds.clone());
        root_ctx.set_static_context(&ACTIVE_WINDOW, Default::default());
        root_ctx.provide_context(&WINDOW_INSETS, WindowInsets::default());
        root_ctx.set_static_context(&CONTENT_INSETS, WindowInsets::default());
        root_ctx.set_static_context(&OVERLAY_ROOT_KEY, root_view.clone());
        root_ctx.set_static_context(
            &VIEW_REGISTRY_KEY,
            Rc::new(MockRegistry {
                scope: scope.clone(),
                parent: root_view.clone(),
            }) as Rc<dyn NativeViewRegistry<MockView>>,
        );

        let mut child_ctx = root_ctx;
        setup(&mut child_ctx);

        let harness = Self {
            scope,
            root_component,
            root_view,
            color_scheme,
            locale,
            layout_direction,
            lifecycle,
            content_bounds,
            shortcuts,
            app_menu_bars,
            app_trays,
            permissions,
            quit_baseline,
            inter_app,
            activation_sender,
            notification_sender,
        };
        harness.tick();
        harness
    }

    /// Returns all URLs passed to [`ExternalApps::open_url`] so far.
    pub fn opened_urls(&self) -> Vec<String> {
        self.inter_app.opened_urls.borrow().clone()
    }

    /// Returns all payloads passed to [`ExternalApps::share`] so far.
    pub fn shared_contents(&self) -> Vec<ShareContent> {
        self.inter_app.shared.borrow().clone()
    }

    /// Configures the result returned by future [`ExternalApps::open_url`] calls.
    pub fn set_open_url_result(&self, result: Result<bool, InterAppError>) {
        *self.inter_app.open_url_result.borrow_mut() = result;
    }

    /// Configures the result returned by future [`ExternalApps::share`] calls.
    pub fn set_share_result(&self, result: Result<ShareOutcome, InterAppError>) {
        *self.inter_app.share_result.borrow_mut() = result;
    }

    /// Simulates an external app launching or re-activating the app and ticks
    /// the reactive scope so registered [`ExternalApps::on_activation`]
    /// handlers observe the event.
    pub fn trigger_activation(&self, event: ActivationEvent) {
        self.activation_sender.send(event);
        self.tick();
        self.tick();
    }

    /// Queue a tap and tick the scope. The app retains the tap until an
    /// `on_open` handler registers. Returns false if the service is absent
    /// or the queue has closed.
    pub fn trigger_notification_tap(&self, id: NotificationId) -> bool {
        if !self
            .notification_sender
            .as_ref()
            .is_some_and(|sender| sender.send(id))
        {
            return false;
        }
        self.tick();
        self.tick();
        true
    }

    pub fn permissions(&self) -> MockPermissions {
        self.permissions.clone()
    }

    /// Runs the reactive tick loop synchronously.
    pub fn tick(&self) {
        self.scope.tick(&mut Context::from_waker(Waker::noop()));
    }

    pub fn root(&self) -> MockView {
        self.root_view.clone()
    }

    /// Returns the text of every visible [`Label`] in tree order.
    pub fn find_label_text(&self) -> Vec<String> {
        let mut out = Vec::new();
        self.root_view.visit_visible(&mut |view| {
            let node = view.borrow();
            if node.kind == MockKind::Label {
                out.push(node.text.clone());
            }
        });
        out
    }

    pub fn has_label(&self, text: &str) -> bool {
        self.find_label_text().iter().any(|t| t == text)
    }

    /// Finds the first visible enabled [`Button`] with `title` (or matching
    /// [`Accessibility::label`] when the button is icon-only with an empty
    /// title), invokes its callback, and ticks.
    pub fn tap_button(&self, title: &str) -> bool {
        let mut callback = None;
        self.root_view.visit_visible(&mut |view| {
            if callback.is_some() {
                return;
            }
            let node = view.borrow();
            let matches_title = node.text == title
                || (node.text.is_empty()
                    && node.accessibility.as_ref().and_then(|a| a.label.as_deref()) == Some(title));
            if node.kind == MockKind::Button && node.enabled && matches_title {
                callback = node.on_press.clone();
            }
        });
        if let Some(cb) = callback {
            cb();
            self.tick();
            true
        } else {
            false
        }
    }

    /// Finds the first visible enabled [`Pressable`] containing a label matching
    /// `label_text`, invokes its callback, and ticks.
    pub fn tap_pressable(&self, label_text: &str) -> bool {
        let mut callback = None;
        self.root_view.visit_visible(&mut |view| {
            if callback.is_some() {
                return;
            }
            let node = view.borrow();
            if node.kind == MockKind::Pressable && node.enabled {
                let mut found = false;
                view.visit_visible(&mut |desc| {
                    let d = desc.borrow();
                    if d.kind == MockKind::Label && d.text == label_text {
                        found = true;
                    }
                });
                if found {
                    callback = node.on_press.clone();
                }
            }
        });
        if let Some(cb) = callback {
            cb();
            self.tick();
            true
        } else {
            false
        }
    }

    /// Inserts `text` at the current selection of the first visible enabled,
    /// writable [`TextInput`] or [`SecureInput`] via its [`TextEditor`].
    pub fn type_text(&self, text: &str) -> bool {
        let mut editor = None;
        self.root_view.visit_visible(&mut |view| {
            if editor.is_some() {
                return;
            }
            let node = view.borrow();
            if matches!(node.kind, MockKind::TextInput | MockKind::SecureInput)
                && node.enabled
                && !node.read_only
            {
                editor = node.editor.clone();
            }
        });
        if let Some(editor) = editor {
            let sel = editor.with_state(|s| s.selection);
            editor.propose_edit(
                Edit::new(sel.range(), text),
                crate::widgets::EditOrigin::User,
            );
            self.tick();
            true
        } else {
            false
        }
    }

    /// Toggles the first visible enabled [`Toggle`] to `on` and ticks.
    pub fn set_toggle(&self, on: bool) -> bool {
        let mut callback = None;
        self.root_view.visit_visible(&mut |view| {
            if callback.is_some() {
                return;
            }
            let node = view.borrow();
            if node.kind == MockKind::Toggle && node.enabled {
                callback = node.on_toggle.clone();
            }
        });
        if let Some(cb) = callback {
            cb(on);
            self.tick();
            true
        } else {
            false
        }
    }

    /// Selects tab `index` on the first visible [`TabView`] and ticks.
    pub fn select_tab(&self, index: usize) -> bool {
        let mut callback = None;
        self.root_view.visit_visible(&mut |view| {
            if callback.is_some() {
                return;
            }
            let node = view.borrow();
            if node.kind == MockKind::TabView {
                callback = node.on_select.clone();
            }
        });
        if let Some(cb) = callback {
            cb(index);
            self.tick();
            true
        } else {
            false
        }
    }

    /// Selects option `index` on the first visible [`Picker`] and ticks.
    pub fn select_picker(&self, index: usize) -> bool {
        let mut callback = None;
        self.root_view.visit_visible(&mut |view| {
            if callback.is_some() {
                return;
            }
            let node = view.borrow();
            if node.kind == MockKind::Picker {
                callback = node.on_select.clone();
            }
        });
        if let Some(cb) = callback {
            cb(index);
            self.tick();
            true
        } else {
            false
        }
    }

    /// Presses an action button on the currently open [`Alert`] and ticks.
    pub fn press_alert_action(&self, title: &str) -> bool {
        let mut found: Option<(StoredSignal<bool>, Rc<dyn Fn()>)> = None;
        self.root_view.visit_visible(&mut |view| {
            if found.is_some() {
                return;
            }
            let node = view.borrow();
            if node.kind == MockKind::Alert
                && let Some(open) = &node.alert_open
                && let Some(action) = node.alert_actions.iter().find(|a| a.title == title)
            {
                found = Some((open.clone(), action.on_press.clone()));
            }
        });
        if let Some((open, on_press)) = found {
            open.update_if_changes(false);
            on_press();
            self.tick();
            true
        } else {
            false
        }
    }

    /// Returns `(message, optional_action_label)` for the currently visible toast.
    pub fn active_toast(&self) -> Option<(String, Option<String>)> {
        let mut found = None;
        self.root_view.visit_visible(&mut |view| {
            if found.is_some() {
                return;
            }
            let node = view.borrow();
            if node.kind == MockKind::Toast {
                found = Some((node.text.clone(), node.toast_action_label.clone()));
            }
        });
        found
    }

    /// Presses the action button on the currently visible toast and ticks.
    pub fn press_toast_action(&self) -> bool {
        let mut found: Option<(ToastController, u64)> = None;
        self.root_view.visit_visible(&mut |view| {
            if found.is_some() {
                return;
            }
            let node = view.borrow();
            if node.kind == MockKind::Toast
                && node.toast_action_label.is_some()
                && let (Some(controller), Some(id)) = (&node.toast_controller, node.toast_id)
            {
                found = Some((controller.clone(), id));
            }
        });
        if let Some((controller, id)) = found {
            controller.trigger_action(id);
            self.tick();
            true
        } else {
            false
        }
    }

    /// Dismisses the currently visible toast (simulating timer expiry or user
    /// dismissal) and ticks.
    pub fn dismiss_toast(&self) -> bool {
        let mut found: Option<(ToastController, u64)> = None;
        self.root_view.visit_visible(&mut |view| {
            if found.is_some() {
                return;
            }
            let node = view.borrow();
            if node.kind == MockKind::Toast
                && let (Some(controller), Some(id)) = (&node.toast_controller, node.toast_id)
            {
                found = Some((controller.clone(), id));
            }
        });
        if let Some((controller, id)) = found {
            controller.complete(id);
            self.tick();
            true
        } else {
            false
        }
    }
    /// currently open [`Sheet`], if any.
    pub fn sheet_options(&self) -> Option<crate::widgets::SheetOptions> {
        let mut options = None;
        self.root_view.visit_visible(&mut |view| {
            if options.is_some() {
                return;
            }
            let node = view.borrow();
            if node.kind == MockKind::Sheet {
                options = node.sheet_options;
            }
        });
        options
    }

    /// Simulates a user-initiated dismissal of the currently open [`Sheet`].
    pub fn dismiss_sheet(&self) -> bool {
        let mut dismiss = None;
        self.root_view.visit_visible(&mut |view| {
            if dismiss.is_some() {
                return;
            }
            let node = view.borrow();
            if node.kind == MockKind::Sheet {
                dismiss = node.dismiss_sheet.clone();
            }
        });
        if let Some(dismiss) = dismiss {
            dismiss();
            self.tick();
            true
        } else {
            false
        }
    }

    /// Returns whether a visible [`NavigationDrawer`] is currently open.
    pub fn is_drawer_open(&self) -> bool {
        let mut is_open = false;
        self.root_view.visit_visible(&mut |view| {
            let node = view.borrow();
            if node.kind == MockKind::NavigationDrawer && node.drawer_open {
                is_open = true;
            }
        });
        is_open
    }

    /// Returns the configured drawer width of the first visible [`NavigationDrawer`].
    pub fn drawer_width(&self) -> Option<f32> {
        let mut width = None;
        self.root_view.visit_visible(&mut |view| {
            if width.is_some() {
                return;
            }
            let node = view.borrow();
            if node.kind == MockKind::NavigationDrawer {
                width = node.drawer_width;
            }
        });
        width
    }

    /// Simulates a user-initiated dismissal of an open [`NavigationDrawer`].
    pub fn dismiss_drawer(&self) -> bool {
        let mut dismiss = None;
        self.root_view.visit_visible(&mut |view| {
            if dismiss.is_some() {
                return;
            }
            let node = view.borrow();
            if node.kind == MockKind::NavigationDrawer && node.drawer_open {
                dismiss = node.dismiss_drawer.clone();
            }
        });
        if let Some(dismiss) = dismiss {
            dismiss();
            self.tick();
            true
        } else {
            false
        }
    }

    /// Simulates system Back with modal priority: closes an open drawer first,
    /// then an open sheet, then pops a `NavigationStack` via its Back button.
    pub fn press_back(&self) -> bool {
        self.dismiss_drawer() || self.dismiss_sheet() || self.tap_button("Back")
    }

    /// Triggers an item from the first visible [`ContextMenu`] matching `title`.
    pub fn trigger_menu_item(&self, title: &str) -> bool {
        let mut callback = None;
        self.root_view.visit_visible(&mut |view| {
            if callback.is_some() {
                return;
            }
            let node = view.borrow();
            if node.kind == MockKind::ContextMenu
                && let Some(item) = node.menu_items.iter().find(|i| i.title == title)
            {
                callback = Some(item.on_press.clone());
            }
        });
        if let Some(cb) = callback {
            cb();
            self.tick();
            true
        } else {
            false
        }
    }

    /// Returns the active app-level [`MenuBar`] snapshot, if one is mounted at
    /// the application root.
    pub fn app_menu_bar(&self) -> Option<Vec<MockMenuSnapshot>> {
        self.app_menu_bars
            .borrow()
            .last()
            .map(|(_, bar)| bar.snapshot())
    }

    fn find_window_menu_bar(&self, window_title: Option<&str>) -> Option<LiveMockMenuBar> {
        let mut found = None;
        self.root_view.visit_visible(&mut |view| {
            let node = view.borrow();
            if node.kind == MockKind::Window
                && window_title.is_none_or(|title| node.text == title)
                && let Some(stack) = &node.menu_bar_stack
                && let Some((_, bar)) = stack.borrow().last()
            {
                found = Some(bar.clone());
            }
        });
        found
    }

    /// Returns the active [`MenuBar`] snapshot for the window matching
    /// `window_title` (falling back to the app-level menu bar if that window
    /// does not mount its own).
    pub fn window_menu_bar(&self, window_title: &str) -> Option<Vec<MockMenuSnapshot>> {
        self.find_window_menu_bar(Some(window_title))
            .map(|bar| bar.snapshot())
            .or_else(|| self.app_menu_bar())
    }

    /// Returns the effective active [`MenuBar`] snapshot (the topmost visible
    /// window's menu bar, or the app-level menu bar if none).
    pub fn menu_bar(&self) -> Option<Vec<MockMenuSnapshot>> {
        self.active_menu_bar().map(|bar| bar.snapshot())
    }

    fn active_menu_bar(&self) -> Option<LiveMockMenuBar> {
        self.find_window_menu_bar(None).or_else(|| {
            self.app_menu_bars
                .borrow()
                .last()
                .map(|(_, bar)| bar.clone())
        })
    }

    /// Triggers an enabled item in the effective [`MenuBar`] along `path`
    /// (for example `&["File", "Save"]` or `&["View", "Theme", "Dark"]`) and
    /// ticks. Works for action items, checkboxes, and radio options.
    pub fn trigger_menu_bar_item(&self, path: &[&str]) -> bool {
        let Some(invoker) = self
            .active_menu_bar()
            .and_then(|bar| bar.find_invoker(path))
        else {
            return false;
        };
        invoker();
        self.tick();
        true
    }

    /// Triggers an enabled item in the named window's [`MenuBar`] (or app-level
    /// fallback) along `path` and ticks.
    pub fn trigger_window_menu_bar_item(&self, window_title: &str, path: &[&str]) -> bool {
        let bar = self.find_window_menu_bar(Some(window_title)).or_else(|| {
            self.app_menu_bars
                .borrow()
                .last()
                .map(|(_, bar)| bar.clone())
        });
        let Some(invoker) = bar.and_then(|bar| bar.find_invoker(path)) else {
            return false;
        };
        invoker();
        self.tick();
        true
    }

    /// Returns snapshots of all currently mounted [`SystemTray`] items in mount
    /// order.
    pub fn tray_icons(&self) -> Vec<MockTraySnapshot> {
        self.app_trays
            .borrow()
            .iter()
            .map(|(_, tray)| tray.snapshot())
            .collect()
    }

    /// Dispatches a [`TrayEvent`] to the tray item at `index` and ticks.
    /// Returns `false` if no tray exists at `index` or it is hidden.
    pub fn trigger_tray_event(&self, index: usize, event: TrayEvent) -> bool {
        let tray = self
            .app_trays
            .borrow()
            .get(index)
            .map(|(_, tray)| tray.clone());
        let Some(tray) = tray else {
            return false;
        };
        if !*tray.visible.borrow() {
            return false;
        }
        tray.handlers.dispatch(event);
        self.tick();
        true
    }

    /// Triggers an enabled menu entry in the tray item at `index` along `path`
    /// (for example `&["Open Window"]` or `&["Mode", "Dark"]`) and ticks.
    /// Supports action items, checkboxes, radio options, and `StandardMenuItem::Quit`.
    pub fn trigger_tray_menu_item(&self, index: usize, path: &[&str]) -> bool {
        let tray = self
            .app_trays
            .borrow()
            .get(index)
            .map(|(_, tray)| tray.clone());
        let Some(tray) = tray else {
            return false;
        };
        if !*tray.visible.borrow() {
            return false;
        }
        let Some(items) = tray.menu_items.as_ref() else {
            return false;
        };
        let Some(invoker) = find_mock_item_invoker(&items.borrow(), path) else {
            return false;
        };
        tray.handlers.dispatch(TrayEvent::MenuOpening);
        invoker();
        tray.handlers.dispatch(TrayEvent::MenuClosed);
        self.tick();
        true
    }

    /// Returns whether `quit_app()` has been called since this harness was
    /// created (or since [`reset_quit_requested`](Self::reset_quit_requested)).
    pub fn quit_requested(&self) -> bool {
        MOCK_QUIT_COUNT.with(|c| c.get() > self.quit_baseline.get())
    }

    /// Resets the quit-requested watermark for subsequent assertions.
    pub fn reset_quit_requested(&self) {
        self.quit_baseline.set(MOCK_QUIT_COUNT.with(|c| c.get()));
    }

    /// Delivers one native input event to the first visible window with the
    /// given title and ticks. Returns whether the window had an input handler.
    pub fn send_input(&self, title: &str, event: crate::widgets::InputEvent) -> bool {
        let Some(handler) = self
            .window_view(Some(title))
            .and_then(|view| view.borrow().on_input.clone())
        else {
            return false;
        };
        handler(event);
        self.tick();
        true
    }

    fn window_view(&self, title: Option<&str>) -> Option<MockView> {
        let mut window = None;
        self.root_view.visit_visible(&mut |view| {
            let node = view.borrow();
            if window.is_none()
                && node.kind == MockKind::Window
                && title.is_none_or(|title| node.text == title)
            {
                window = Some(view.clone());
            }
        });
        window
    }

    /// Invokes the first visible window's close handler and ticks the scope.
    pub fn request_window_close(&self) -> bool {
        self.request_close(None).unwrap_or(true)
    }

    /// Requests a user close on a particular window. Returns None if the
    /// window is absent, or Some indicating whether the close was allowed.
    pub fn request_window_close_named(&self, title: &str) -> Option<bool> {
        self.request_close(Some(title))
    }

    fn request_close(&self, title: Option<&str>) -> Option<bool> {
        let handler = self.window_view(title)?.borrow().on_close_request.clone();
        let allowed = handler.is_none_or(|handler| handler());
        self.tick();
        Some(allowed)
    }

    /// Returns the first visible node's [`Accessibility`] metadata whose label
    /// matches `label`.
    pub fn find_accessibility_label(&self, label: &str) -> Option<Accessibility> {
        let mut found = None;
        self.root_view.visit_visible(&mut |view| {
            if found.is_some() {
                return;
            }
            let node = view.borrow();
            if let Some(a11y) = &node.accessibility
                && a11y.label.as_deref() == Some(label)
            {
                found = Some(a11y.clone());
            }
        });
        found
    }

    pub fn set_color_scheme(&self, scheme: ColorScheme) {
        self.color_scheme.update_if_changes(scheme);
        self.tick();
    }

    pub fn set_locale(&self, locale: impl Into<String>) {
        self.locale.update_if_changes(locale.into());
        self.tick();
    }

    pub fn set_layout_direction(&self, direction: LayoutDirection) {
        self.layout_direction.update_if_changes(direction);
        self.tick();
    }

    pub fn set_lifecycle(&self, state: AppLifecycle) {
        self.lifecycle.update_if_changes(state);
        self.tick();
    }

    /// Simulates a window resize or device rotation by updating
    /// [`CONTENT_BOUNDS`] and ticking.
    pub fn set_content_bounds(&self, bounds: ContentBounds) {
        self.content_bounds
            .update_if_changes(ContentBounds::sanitized(bounds.width, bounds.height));
        self.tick();
    }

    /// Dispatches to the window's [`ShortcutRegistry`] first, then to the active
    /// menu bar's actions and toggles. Ticks if a handler consumed the shortcut.
    pub fn press_shortcut(&self, shortcut: KeyShortcut) -> bool {
        let mut text_input_focused = false;
        self.root_view.visit_visible(&mut |view| {
            let node = view.borrow();
            if matches!(node.kind, MockKind::TextInput | MockKind::SecureInput) && node.focused {
                text_input_focused = true;
            }
        });
        if self.shortcuts.dispatch(shortcut, text_input_focused) {
            self.tick();
            return true;
        }
        if text_input_focused && !shortcut.allows_when_text_focused() {
            return false;
        }
        let Some(invoker) = self.active_menu_bar().and_then(|bar| {
            bar.menus
                .iter()
                .rev()
                .filter(|menu| *menu.enabled.borrow())
                .find_map(|menu| find_mock_shortcut(&menu.items.borrow(), shortcut))
        }) else {
            return false;
        };
        invoker();
        self.tick();
        true
    }

    /// Triggers the return-key submit callback on the first visible enabled
    /// [`TextInput`] or [`SecureInput`] and ticks.
    pub fn submit_text(&self) -> bool {
        let mut submit = None;
        self.root_view.visit_visible(&mut |view| {
            if submit.is_some() {
                return;
            }
            let node = view.borrow();
            if matches!(node.kind, MockKind::TextInput | MockKind::SecureInput) && node.enabled {
                submit = node.on_submit.clone();
            }
        });
        if let Some(cb) = submit {
            cb();
            self.tick();
            true
        } else {
            false
        }
    }

    pub fn dispose(self) {
        self.scope.dispose_component(self.root_component);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::widgets::{
        AccessibilityRole, AlertActionRole, CommonModifiers, DesktopWindow, EdgeInsets, Flex,
        FlexDirection, FlexProps, HostedWindow, MenuItemRole, NavStack, Window, WindowIconSupport,
    };
    use kale_core::IntoSignal;
    use std::cell::Cell;

    fn col() -> MockFlex {
        MockFlex::new(
            FlexProps {
                direction: FlexDirection::Column,
                ..Default::default()
            }
            .into_signal(),
        )
    }

    #[test]
    fn box_switches_on_its_own_bounds_and_keeps_its_content_factory() {
        use crate::widgets::BoxWithBounds;
        use kale_core::Show;

        let builds = Rc::new(Cell::new(0));
        let reads = Rc::new(RefCell::new(None));
        let harness = TestHarness::new(|ctx| {
            let builds = builds.clone();
            let reads = reads.clone();
            ctx.child(BoxWithBounds::<MockStack>::new(move |bounds| {
                builds.set(builds.get() + 1);
                reads.replace(Some(bounds.clone()));
                Show::new(
                    move || bounds.read().is_some_and(|bounds| bounds.width >= 320.0),
                    || Box::new(MockLabel::new("wide")),
                    || Box::new(MockLabel::new("compact")),
                )
            }));
        });
        let bounds = reads.borrow_mut().take().unwrap();
        assert_eq!(bounds.read(), None);
        assert_eq!(harness.find_label_text(), ["compact"]);

        harness.set_content_bounds(ContentBounds::new(800.0, 600.0));
        assert_eq!(harness.find_label_text(), ["compact"]);

        let view = harness.root().borrow().children[0].1.clone();
        view.allocate_box(ContentBounds::new(350.0, 100.0));
        harness.tick();
        assert_eq!(harness.find_label_text(), ["wide"]);

        view.allocate_box(ContentBounds::new(0.0, 100.0));
        harness.tick();
        assert_eq!(bounds.read(), Some(ContentBounds::new(0.0, 100.0)));
        assert_eq!(harness.find_label_text(), ["compact"]);
        assert_eq!(builds.get(), 1);
    }

    #[test]
    fn box_breakpoint_uses_the_content_size_after_reactive_padding() {
        use crate::widgets::BoxWithBounds;
        use kale_core::Show;

        let padding = RefCell::new(None);
        let harness = TestHarness::new(|ctx| {
            let insets = ctx.create_signal(EdgeInsets::all(16));
            padding.replace(Some(insets.clone()));
            ctx.child(
                BoxWithBounds::<MockStack>::new(|bounds| {
                    Show::new(
                        move || bounds.read().is_some_and(|bounds| bounds.width >= 320.0),
                        || Box::new(MockLabel::new("wide")),
                        || Box::new(MockLabel::new("compact")),
                    )
                })
                .modifier(Modifier::new().paddings(insets)),
            );
        });
        let view = harness.root().borrow().children[0].1.clone();
        let outer = ContentBounds::new(340.0, 100.0);
        view.allocate_box(outer);
        harness.tick();
        assert_eq!(harness.find_label_text(), ["compact"]);

        padding.into_inner().unwrap().update(EdgeInsets::all(8));
        view.allocate_box(outer);
        harness.tick();
        assert_eq!(harness.find_label_text(), ["wide"]);
    }

    #[test]
    fn rich_label_updates_text_and_runs_together() {
        use crate::widgets::RichTextStyle;

        let signal = RefCell::new(None);
        let harness = TestHarness::new(|ctx| {
            let text = ctx.create_signal(RichText::default());
            signal.replace(Some(text.clone()));
            ctx.child(MockLabel::rich(text).selectable(true));
        });
        let signal = signal.into_inner().unwrap();
        let label = harness.root().borrow().children[0].1.clone();
        let mut builder = RichText::builder();
        builder.push("A 🦀 ").push_styled(
            "bold",
            RichTextStyle {
                weight: Some(FontWeight::Bold),
                ..Default::default()
            },
        );
        let content = builder.build();
        signal.update(content.clone());
        harness.tick();
        {
            let node = label.borrow();
            assert_eq!(node.text, "A 🦀 bold");
            assert_eq!(node.rich_text.as_ref(), Some(&content));
            assert!(node.selectable);
        }
        signal.update(RichText::default());
        harness.tick();
        let node = label.borrow();
        assert!(node.text.is_empty());
        assert!(node.rich_text.as_ref().unwrap().runs().is_empty());
    }

    #[test]
    fn font_family_defaults_overrides_and_reactive_updates() {
        use crate::widgets::{FontFamily, TextStyle};

        let family_slot: Rc<RefCell<Option<StoredSignal<FontFamily>>>> =
            Rc::new(RefCell::new(None));
        let style_slot: Rc<RefCell<Option<StoredSignal<TextStyle>>>> = Rc::new(RefCell::new(None));
        let editor_slot: Rc<RefCell<Option<TextEditor>>> = Rc::new(RefCell::new(None));

        let harness = TestHarness::new({
            let family_slot = family_slot.clone();
            let style_slot = style_slot.clone();
            let editor_slot = editor_slot.clone();
            move |ctx| {
                let live_family = ctx.create_signal(FontFamily::System);
                let live_style = ctx.create_signal(TextStyle::default().monospace());
                *family_slot.borrow_mut() = Some(live_family.clone());
                *style_slot.borrow_mut() = Some(live_style.clone());

                let default_input = TextEditor::new(ctx, "0O1lI");
                let mono_input = TextEditor::new(ctx, "0O1lI");
                let live_input = TextEditor::new(ctx, "0O1lI");
                *editor_slot.borrow_mut() = Some(live_input.clone());

                let default_pw = TextEditor::new(ctx, "secret");
                let mono_pw = TextEditor::new(ctx, "secret");
                let live_pw = TextEditor::new(ctx, "secret");

                ctx.child(
                    MockFlex::new(FlexProps::default().into_signal())
                        .with_child(|_| MockLabel::new("default-label"))
                        .with_child(|_| {
                            MockLabel::new("mono-label").font_family(FontFamily::Monospace)
                        })
                        .with_child({
                            let live_family = live_family.clone();
                            move |_| MockLabel::new("live-label").font_family(live_family)
                        })
                        .with_child(move |_| MockLabel::new("styled-label").text_style(live_style))
                        .with_child(|_| {
                            let mut builder = RichText::builder();
                            builder.push("rich-mono");
                            MockLabel::rich(builder.build().into_signal())
                                .font_family(FontFamily::Monospace)
                        })
                        .with_child(move |_| {
                            MockTextInput::new(default_input).placeholder("default-input")
                        })
                        .with_child(move |_| {
                            MockTextInput::new(mono_input)
                                .placeholder("mono-input")
                                .font_family(FontFamily::Monospace)
                        })
                        .with_child({
                            let live_family = live_family.clone();
                            move |_| {
                                MockTextInput::new(live_input)
                                    .placeholder("live-input")
                                    .font_family(live_family)
                            }
                        })
                        .with_child(move |_| {
                            MockSecureInput::new(default_pw).placeholder("default-pw")
                        })
                        .with_child(move |_| {
                            MockSecureInput::new(mono_pw)
                                .placeholder("mono-pw")
                                .font_family(FontFamily::Monospace)
                        })
                        .with_child(move |_| {
                            MockSecureInput::new(live_pw)
                                .placeholder("live-pw")
                                .font_family(live_family)
                        }),
                );
            }
        });

        let find = |kind: MockKind, match_text: &str| {
            let mut found = Vec::new();
            harness.root().visit_visible(&mut |view| {
                let node = view.borrow();
                if node.kind == kind && (node.text == match_text || node.detail == match_text) {
                    found.push(view.clone());
                }
            });
            assert_eq!(
                found.len(),
                1,
                "expected 1 {kind:?} matching {match_text:?}"
            );
            found.remove(0)
        };

        // Defaults resolve to System without explicit prop.
        let default_label = find(MockKind::Label, "default-label");
        assert_eq!(default_label.borrow().font_family, None);
        assert_eq!(
            default_label.borrow().resolved_font_family(),
            FontFamily::System
        );

        let default_input = find(MockKind::TextInput, "default-input");
        assert_eq!(default_input.borrow().font_family, None);
        assert_eq!(
            default_input.borrow().resolved_font_family(),
            FontFamily::System
        );

        let default_pw = find(MockKind::SecureInput, "default-pw");
        assert_eq!(default_pw.borrow().font_family, None);
        assert_eq!(
            default_pw.borrow().resolved_font_family(),
            FontFamily::System
        );

        // Explicit Monospace on Label, RichLabel, TextInput, SecureInput.
        assert_eq!(
            find(MockKind::Label, "mono-label")
                .borrow()
                .resolved_font_family(),
            FontFamily::Monospace
        );
        assert_eq!(
            find(MockKind::Label, "rich-mono")
                .borrow()
                .resolved_font_family(),
            FontFamily::Monospace
        );
        assert_eq!(
            find(MockKind::TextInput, "mono-input")
                .borrow()
                .resolved_font_family(),
            FontFamily::Monospace
        );
        assert_eq!(
            find(MockKind::SecureInput, "mono-pw")
                .borrow()
                .resolved_font_family(),
            FontFamily::Monospace
        );

        // TextStyle::default().monospace() sets size, weight, and Monospace.
        let styled_label = find(MockKind::Label, "styled-label");
        assert_eq!(styled_label.borrow().font_size, Some(14.0));
        assert_eq!(styled_label.borrow().font_weight, Some(FontWeight::Regular));
        assert_eq!(
            styled_label.borrow().resolved_font_family(),
            FontFamily::Monospace
        );

        // Reactive switching updates all 3 widgets in place and invalidates layout.
        let live_label = find(MockKind::Label, "live-label");
        let live_input = find(MockKind::TextInput, "live-input");
        let live_pw = find(MockKind::SecureInput, "live-pw");
        assert_eq!(
            live_label.borrow().resolved_font_family(),
            FontFamily::System
        );
        assert_eq!(
            live_input.borrow().resolved_font_family(),
            FontFamily::System
        );
        assert_eq!(live_pw.borrow().resolved_font_family(), FontFamily::System);

        let label_inv = live_label.borrow().layout_invalidations;
        let input_inv = live_input.borrow().layout_invalidations;
        let pw_inv = live_pw.borrow().layout_invalidations;

        // No-op update must not trigger redundant layout invalidations.
        family_slot
            .borrow()
            .as_ref()
            .unwrap()
            .update(FontFamily::System);
        harness.tick();
        assert_eq!(live_label.borrow().layout_invalidations, label_inv);
        assert_eq!(live_input.borrow().layout_invalidations, input_inv);
        assert_eq!(live_pw.borrow().layout_invalidations, pw_inv);

        // Switch System -> Monospace.
        family_slot
            .borrow()
            .as_ref()
            .unwrap()
            .update(FontFamily::Monospace);
        harness.tick();
        assert_eq!(
            live_label.borrow().resolved_font_family(),
            FontFamily::Monospace
        );
        assert_eq!(
            live_input.borrow().resolved_font_family(),
            FontFamily::Monospace
        );
        assert_eq!(
            live_pw.borrow().resolved_font_family(),
            FontFamily::Monospace
        );
        assert_eq!(live_label.borrow().layout_invalidations, label_inv + 1);
        assert_eq!(live_input.borrow().layout_invalidations, input_inv + 1);
        assert_eq!(live_pw.borrow().layout_invalidations, pw_inv + 1);

        // Editor state is preserved across font family switches.
        assert_eq!(editor_slot.borrow().as_ref().unwrap().text(), "0O1lI");

        // Switch TextStyle back to System via with_font_family.
        let styled_inv = styled_label.borrow().layout_invalidations;
        style_slot
            .borrow()
            .as_ref()
            .unwrap()
            .update(TextStyle::default().with_font_family(FontFamily::System));
        harness.tick();
        assert_eq!(
            styled_label.borrow().resolved_font_family(),
            FontFamily::System
        );
        assert_eq!(styled_label.borrow().layout_invalidations, styled_inv + 1);
    }

    #[test]
    fn pressable_reacts_to_row_and_enabled_state() {
        let row = RefCell::new(None);
        let selection = RefCell::new(None);
        let enabled = RefCell::new(None);
        let presses = Rc::new(Cell::new(0));
        let harness = TestHarness::new(|ctx| {
            let item = ctx.create_signal("Inbox");
            let selected_item = ctx.create_signal("Inbox");
            let can_press = ctx.create_signal(false);
            row.replace(Some(item.clone()));
            selection.replace(Some(selected_item.clone()));
            enabled.replace(Some(can_press.clone()));
            let label = item.clone();
            let presses = presses.clone();
            ctx.child(
                MockPressable::new(
                    move |_| MockLabel::new(move || label.read().to_owned()),
                    move || presses.set(presses.get() + 1),
                )
                .enabled(true)
                .enabled(can_press)
                .selected(move || selected_item.read() == item.read()),
            );
        });
        let pressable = harness.root().borrow().children[0].1.clone();
        assert!(pressable.borrow().pressable_selected);
        assert!(!harness.tap_pressable("Inbox"));
        assert_eq!(presses.get(), 0);

        row.into_inner().unwrap().update("Archive");
        let enabled = enabled.into_inner().unwrap();
        enabled.update(true);
        harness.tick();
        assert!(!pressable.borrow().pressable_selected);

        selection.into_inner().unwrap().update("Archive");
        harness.tick();
        assert!(harness.tap_pressable("Archive"));
        assert_eq!(presses.get(), 1);
        assert!(pressable.borrow().pressable_selected);

        let callback = pressable.borrow().on_press.clone().unwrap();
        enabled.update(false);
        assert!(pressable.borrow().enabled);
        callback();
        assert_eq!(presses.get(), 1);
        harness.tick();
        assert!(!pressable.borrow().enabled);
    }

    #[test]
    fn hosted_window_uses_only_host_bounds_across_rotation() {
        fn mount<P: Platform>(ctx: &mut SetupContext)
        where
            P::Window: HostedWindow,
        {
            ctx.child(P::Window::hosted("Inbox", |ctx: &mut SetupContext| {
                let bounds = ctx.use_context(&CONTENT_BOUNDS).unwrap();
                ctx.child(P::Label::new(move || {
                    let size = bounds.read();
                    format!("{} × {}", size.width, size.height)
                }));
            }));
        }

        let harness = TestHarness::new(mount::<MockPlatform>);
        assert!(harness.has_label("0 × 0"));
        harness.set_content_bounds(ContentBounds::new(360.0, 640.0));
        assert!(harness.has_label("360 × 640"));
        harness.set_content_bounds(ContentBounds::new(640.0, 360.0));
        assert!(harness.has_label("640 × 360"));
    }

    #[test]
    fn desktop_window_capabilities_and_legacy_calls_preserve_behavior() {
        fn settings<P: Platform>(focus: FocusHandle) -> P::Window
        where
            P::Window: DesktopWindow + WindowIconSupport,
        {
            let window = P::Window::new("Settings", (), 480.0, 320.0)
                .with_min_size(400.0, 280.0)
                .with_focus_handle(focus)
                .with_close_request(|| false);
            if P::Window::supports_window_icon() {
                window.with_icon(WindowIcon::rgba(1, 1, vec![255; 4]))
            } else {
                window
            }
        }

        let settings_focus = Rc::new(RefCell::new(None));
        let legacy_focus = Rc::new(RefCell::new(None));
        let settings_slot = settings_focus.clone();
        let legacy_slot = legacy_focus.clone();
        let harness = TestHarness::new(move |ctx| {
            let settings_handle = FocusHandle::new(ctx);
            let legacy_handle = FocusHandle::new(ctx);
            *settings_slot.borrow_mut() = Some(settings_handle.clone());
            *legacy_slot.borrow_mut() = Some(legacy_handle.clone());
            ctx.child(settings::<MockPlatform>(settings_handle));
            #[allow(deprecated)]
            ctx.child(
                MockWindow::new("Legacy", (), 480.0, 320.0)
                    .min_size(400.0, 280.0)
                    .focus_handle(legacy_handle)
                    .icon(WindowIcon::rgba(1, 1, vec![255; 4]))
                    .on_close_request(|| false),
            );
        });
        for title in ["Settings", "Legacy"] {
            let view = harness.window_view(Some(title)).unwrap();
            assert_eq!(
                view.borrow().window_min_size,
                ContentBounds::new(400.0, 280.0)
            );
            assert!(view.borrow().window_icon.is_some());
            assert_eq!(harness.request_window_close_named(title), Some(false));
        }

        let settings_handle = settings_focus.borrow().clone().unwrap();
        let legacy_handle = legacy_focus.borrow().clone().unwrap();
        assert!(!settings_handle.is_focused().read());
        assert!(legacy_handle.is_focused().read());

        settings_handle.request_focus();
        harness.tick();
        assert!(settings_handle.is_focused().read());
        assert!(!legacy_handle.is_focused().read());

        legacy_handle.request_focus();
        harness.tick();
        assert!(!settings_handle.is_focused().read());
        assert!(legacy_handle.is_focused().read());
    }

    #[test]
    fn secondary_window_follows_app_state_and_native_activation() {
        use kale_core::Show;
        use std::cell::Cell;

        let open = RefCell::new(None);
        let main_focus = RefCell::new(None);
        let settings_focus = RefCell::new(None);
        let minimum = RefCell::new(None);
        let icon = RefCell::new(None);
        let allow = Rc::new(Cell::new(false));
        let requests = Rc::new(Cell::new(0));
        let disposals = Rc::new(Cell::new(0));
        let harness = TestHarness::new(|ctx| {
            let visible = ctx.create_signal(true);
            let main = FocusHandle::new(ctx);
            let settings = FocusHandle::new(ctx);
            let size = ctx.create_signal(ContentBounds::new(300.0, 200.0));
            let image = ctx.create_signal(WindowIcon::rgba(1, 1, vec![1, 2, 3, 255]));
            open.replace(Some(visible.clone()));
            main_focus.replace(Some(main.clone()));
            settings_focus.replace(Some(settings.clone()));
            minimum.replace(Some(size.clone()));
            icon.replace(Some(image.clone()));
            ctx.child(MockWindow::new("Main", (), 600.0, 400.0).with_focus_handle(main));
            let allowed = allow.clone();
            let count = requests.clone();
            let cleaned = disposals.clone();
            let show = visible.clone();
            ctx.child(Show::new(
                move || show.read(),
                move || {
                    let close = visible.clone();
                    let allowed = allowed.clone();
                    let count = count.clone();
                    let cleaned = cleaned.clone();
                    Box::new(
                        MockWindow::new(
                            "Settings",
                            move |ctx: &mut SetupContext| {
                                ctx.on_cleanup(move || cleaned.set(cleaned.get() + 1));
                            },
                            420.0,
                            320.0,
                        )
                        .with_min_size_signal(size.clone())
                        .with_icon(image.clone())
                        .with_focus_handle(settings.clone())
                        .with_close_request(move || {
                            count.set(count.get() + 1);
                            if allowed.get() {
                                close.update(false);
                            }
                            allowed.get()
                        }),
                    )
                },
                || Box::new(()),
            ));
        });
        let main = main_focus.into_inner().unwrap();
        let settings = settings_focus.into_inner().unwrap();
        let open = open.into_inner().unwrap();
        assert!(settings.is_focused().read());
        main.request_focus();
        harness.tick();
        assert!(main.is_focused().read());
        assert!(!settings.is_focused().read());
        settings.request_focus();
        harness.tick();
        assert!(settings.is_focused().read());
        assert!(!main.is_focused().read());

        let view = harness.window_view(Some("Settings")).unwrap();
        assert_eq!(
            view.borrow().window_min_size,
            ContentBounds::new(300.0, 200.0)
        );
        assert!(view.borrow().window_icon.is_some());
        minimum
            .into_inner()
            .unwrap()
            .update(ContentBounds::new(450.0, -1.0));
        icon.into_inner().unwrap().update(None);
        harness.tick();
        assert_eq!(
            view.borrow().window_min_size,
            ContentBounds::new(450.0, 0.0)
        );
        assert!(view.borrow().window_icon.is_none());

        assert_eq!(harness.request_window_close_named("Settings"), Some(false));
        assert_eq!(disposals.get(), 0);
        open.update(false);
        harness.tick();
        assert_eq!(requests.get(), 1);
        assert_eq!(disposals.get(), 1);
        assert!(!settings.is_focused().read());
        assert_eq!(harness.request_window_close_named("Settings"), None);
        open.update(true);
        harness.tick();
        assert!(settings.is_focused().read());
        allow.set(true);
        assert_eq!(harness.request_window_close_named("Settings"), Some(true));
        assert_eq!(requests.get(), 2);
        assert_eq!(disposals.get(), 2);
        assert!(harness.window_view(Some("Settings")).is_none());
        assert!(harness.window_view(Some("Main")).is_some());
    }

    #[test]
    fn re_requesting_focus_on_active_window_does_not_emit_spurious_blur() {
        use kale_core::Show;
        use std::cell::Cell;

        let open = RefCell::new(None);
        let focus = RefCell::new(None);
        let focus_changes = Rc::new(Cell::new(0usize));
        let harness = TestHarness::new(|ctx| {
            let visible = ctx.create_signal(false);
            let handle = FocusHandle::new(ctx);
            open.replace(Some(visible.clone()));
            focus.replace(Some(handle.clone()));

            let focused = handle.is_focused();
            let changes = focus_changes.clone();
            ctx.create_effect(move |_, _| {
                let _ = focused.read();
                changes.set(changes.get() + 1);
            });

            ctx.child(Show::new(
                move || visible.read(),
                move || {
                    Box::new(
                        MockWindow::new("Settings", (), 400.0, 300.0)
                            .with_icon(WindowIcon::rgba(1, 1, vec![1, 2, 3, 255]))
                            .with_focus_handle(handle.clone()),
                    )
                },
                || Box::new(()),
            ));
        });
        let open = open.into_inner().unwrap();
        let focus = focus.into_inner().unwrap();
        assert_eq!(focus_changes.get(), 1); // initial false

        open.update(true);
        focus.request_focus();
        harness.tick();
        harness.tick();
        assert!(focus.is_focused().read());
        let after_open = focus_changes.get();
        assert_eq!(after_open, 2);

        // Requesting focus again while already active must not bounce true -> false -> true.
        focus.request_focus();
        harness.tick();
        harness.tick();
        assert!(focus.is_focused().read());
        assert_eq!(focus_changes.get(), after_open);
    }

    #[test]
    fn input_is_window_scoped_and_stops_on_disposal() {
        use crate::widgets::{InputEvent, Key, KeyModifiers, Point, PointerButton, PointerPhase};
        use kale_core::Show;

        let visible = RefCell::new(None);
        let events = Rc::new(RefCell::new(Vec::new()));
        let received = events.clone();
        let harness = TestHarness::new(|ctx| {
            let show = ctx.create_signal(true);
            visible.replace(Some(show.clone()));
            ctx.child(MockWindow::new("Other", (), 200.0, 100.0));
            ctx.child(Show::new(
                move || show.read(),
                move || {
                    let received = received.clone();
                    Box::new(
                        MockWindow::new("Editor", (), 200.0, 100.0)
                            .on_input(move |event| received.borrow_mut().push(event)),
                    )
                },
                || Box::new(()),
            ));
        });
        let input = [
            InputEvent::Key {
                key: Some(Key::char('a')),
                code: 4,
                modifiers: KeyModifiers::PRIMARY,
                pressed: true,
            },
            InputEvent::Pointer {
                phase: PointerPhase::Down,
                position: Point::new(12.5, 34.0),
                id: 0,
                button: Some(PointerButton::Primary),
            },
            InputEvent::Scroll {
                delta: Point::new(0.0, -1.0),
            },
        ];
        assert!(!harness.send_input("Other", input[0]));
        for event in input {
            assert!(harness.send_input("Editor", event));
        }
        visible.into_inner().unwrap().update(false);
        harness.tick();
        assert!(!harness.send_input("Editor", input[0]));
        assert_eq!(*events.borrow(), input);
    }

    #[test]
    fn counter_button_and_text_input_work_headlessly() {
        let harness = TestHarness::new(|ctx| {
            let count = ctx.create_signal(0usize);
            let editor = TextEditor::new(ctx, "hi");
            ctx.child(
                col()
                    .with_child({
                        let count = count.clone();
                        move |_| MockLabel::new(move || format!("Count: {}", count.read()))
                    })
                    .with_child(move |_| {
                        MockButton::new("Add", move || count.update(count.read() + 1))
                    })
                    .with_child({
                        let editor = editor.clone();
                        move |_| MockTextInput::new(editor)
                    })
                    .with_child(move |_| {
                        MockLabel::new(move || format!("Text: {}", editor.text().read()))
                    }),
            );
        });

        assert!(harness.has_label("Count: 0"));
        assert!(harness.has_label("Text: hi"));
        assert!(harness.tap_button("Add"));
        assert!(harness.has_label("Count: 1"));
        assert!(harness.type_text("!"));
        assert!(harness.has_label("Text: hi!"));
    }

    #[test]
    fn tab_view_retains_state_and_syncs_native_and_app_selection() {
        let disposed_tabs = Rc::new(Cell::new(0usize));
        let disposed_clone = disposed_tabs.clone();
        let harness = TestHarness::new(move |ctx| {
            let tab = ctx.create_signal(1usize); // Non-zero initial selection
            let d0 = disposed_clone.clone();
            let d1 = disposed_clone.clone();
            ctx.child(
                TabView::<MockPlatform>::new(tab.clone())
                    .tab("Browse", move |ctx| {
                        ctx.on_cleanup(move || d0.set(d0.get() + 1));
                        let count = ctx.create_signal(0usize);
                        col()
                            .with_child({
                                let count = count.clone();
                                move |_| MockLabel::new(move || format!("Browse {}", count.read()))
                            })
                            .with_child(move |_| {
                                MockButton::new("Inc Browse", move || {
                                    count.update(count.read() + 1)
                                })
                            })
                    })
                    .tab("Settings", move |ctx| {
                        ctx.on_cleanup(move || d1.set(d1.get() + 1));
                        let tab = tab.clone();
                        col()
                            .with_child(|_| MockLabel::new("Settings tab"))
                            .with_child(move |_| {
                                MockButton::new("Jump Browse", move || tab.update(0usize))
                            })
                    }),
            );
        });

        // Initial selection is tab 1.
        assert!(harness.has_label("Settings tab"));
        assert!(!harness.has_label("Browse 0"));

        // App-driven selection switches to tab 0.
        assert!(harness.tap_button("Jump Browse"));
        assert!(harness.has_label("Browse 0"));
        assert!(harness.tap_button("Inc Browse"));
        assert!(harness.has_label("Browse 1"));

        // Native selection switches to tab 1 and back to tab 0; Browse state is retained.
        assert!(harness.select_tab(1));
        assert!(harness.has_label("Settings tab"));
        assert!(harness.select_tab(0));
        assert!(harness.has_label("Browse 1"));
        assert_eq!(disposed_tabs.get(), 0);

        harness.dispose();
        assert_eq!(disposed_tabs.get(), 2);
    }

    #[test]
    fn navigation_stack_overlays_accessibility_and_close_request() {
        let close_allowed = Rc::new(Cell::new(false));
        let close_flag = close_allowed.clone();
        let harness = TestHarness::new(move |ctx| {
            let nav = NavStack::new(ctx, "home");
            let show_alert = ctx.create_signal(false);
            let show_sheet = ctx.create_signal(false);
            let status = ctx.create_signal(String::from("idle"));
            let dir = ctx.use_context(&LAYOUT_DIRECTION).unwrap();

            ctx.child(
                MockWindow::new(
                    "Test",
                    NavigationStack::<MockPlatform, &'static str>::new(nav.clone(), move |route| {
                        match *route {
                            "home" => {
                                let nav = nav.clone();
                                let show_alert = show_alert.clone();
                                let show_sheet = show_sheet.clone();
                                let status = status.clone();
                                let dir = dir.clone();
                                Box::new(move |ctx: &mut SetupContext| {
                                    let visits = ctx.create_signal(0usize);
                                    ctx.child(
                                        col()
                                            .with_child({
                                                let visits = visits.clone();
                                                move |_| {
                                                    MockLabel::new(move || {
                                                        format!("Home {}", visits.read())
                                                    })
                                                    .modifier(
                                                        Modifier::new().accessibility(
                                                            Accessibility::new()
                                                                .label("Home counter")
                                                                .role(AccessibilityRole::Header),
                                                        ),
                                                    )
                                                }
                                            })
                                            .with_child({
                                                let status = status.clone();
                                                move |_| {
                                                    MockLabel::new(move || {
                                                        format!("Status: {}", status.read())
                                                    })
                                                }
                                            })
                                            .with_child(move |_| {
                                                MockLabel::new(move || {
                                                    format!("Dir: {:?}", dir.read())
                                                })
                                            })
                                            .with_child(move |_| {
                                                MockButton::new("Bump", move || {
                                                    visits.update(visits.read() + 1)
                                                })
                                            })
                                            .with_child(move |_| {
                                                MockButton::new("Push", move || nav.push("detail"))
                                            })
                                            .with_child({
                                                let show_alert = show_alert.clone();
                                                move |_| {
                                                    MockButton::new("Alert", move || {
                                                        show_alert.update(true)
                                                    })
                                                }
                                            })
                                            .with_child({
                                                let show_sheet = show_sheet.clone();
                                                move |_| {
                                                    MockButton::new("Sheet", move || {
                                                        show_sheet.update(true)
                                                    })
                                                }
                                            })
                                            .with_child({
                                                let status = status.clone();
                                                move |_| {
                                                    ContextMenu::<MockPlatform>::new(
                                                        MockLabel::new("Card"),
                                                    )
                                                    .item_with_role(
                                                        "Archive",
                                                        MenuItemRole::Destructive,
                                                        move || {
                                                            status.update("archived".to_string())
                                                        },
                                                    )
                                                }
                                            })
                                            .with_child({
                                                let status = status.clone();
                                                move |_| {
                                                    Alert::<MockPlatform>::new(
                                                        show_alert.clone(),
                                                        "Delete?",
                                                        "Really?",
                                                    )
                                                    .action(
                                                        "Confirm",
                                                        AlertActionRole::Destructive,
                                                        move || {
                                                            status.update("confirmed".to_string())
                                                        },
                                                    )
                                                }
                                            })
                                            .with_child(move |_| {
                                                Sheet::<MockPlatform>::new(
                                                    show_sheet.clone(),
                                                    |_| MockLabel::new("Inside sheet"),
                                                )
                                            }),
                                    );
                                })
                            }
                            _ => {
                                let nav = nav.clone();
                                Box::new(move |ctx: &mut SetupContext| {
                                    ctx.child(
                                        col()
                                            .with_child(|_| MockLabel::new("Detail view"))
                                            .with_child(move |_| {
                                                MockButton::new("Pop", move || {
                                                    nav.pop();
                                                })
                                            }),
                                    );
                                })
                            }
                        }
                    }),
                    400.0,
                    300.0,
                )
                .with_close_request(move || close_flag.get()),
            );
        });

        // Accessibility metadata
        let a11y = harness.find_accessibility_label("Home counter").unwrap();
        assert_eq!(a11y.role, Some(AccessibilityRole::Header));

        // Layout direction reactivity
        assert!(harness.has_label("Dir: Ltr"));
        harness.set_layout_direction(LayoutDirection::Rtl);
        assert!(harness.has_label("Dir: Rtl"));

        // Navigation push & pop preserves home counter
        assert!(harness.tap_button("Bump"));
        assert!(harness.has_label("Home 1"));
        assert!(harness.tap_button("Push"));
        assert!(harness.has_label("Detail view"));
        assert!(!harness.has_label("Home 1"));
        assert!(harness.tap_button("Pop"));
        assert!(harness.has_label("Home 1"));

        // Alert
        assert!(harness.tap_button("Alert"));
        assert!(harness.press_alert_action("Confirm"));
        assert!(harness.has_label("Status: confirmed"));

        // Sheet open & native dismiss
        assert!(harness.tap_button("Sheet"));
        assert!(harness.has_label("Inside sheet"));
        assert!(harness.dismiss_sheet());
        assert!(!harness.has_label("Inside sheet"));

        // Context menu
        assert!(harness.trigger_menu_item("Archive"));
        assert!(harness.has_label("Status: archived"));

        // Window close request hook
        assert!(!harness.request_window_close());
        close_allowed.set(true);
        assert!(harness.request_window_close());
    }

    #[test]
    fn sheet_options_and_single_dismiss_update() {
        let transitions = Rc::new(RefCell::new(Vec::<bool>::new()));
        let transitions_effect = transitions.clone();

        let harness = TestHarness::new(move |ctx| {
            let open = ctx.create_signal(false);
            {
                let open = open.clone();
                let transitions = transitions_effect.clone();
                ctx.create_effect(move |_, _| {
                    transitions.borrow_mut().push(open.read());
                });
            }
            let open_btn = open.clone();
            let open_close = open.clone();
            let body = MockFlex::new(FlexProps::default().into_signal())
                .with_child(move |_| {
                    MockButton::new("Open", move || open_btn.update_if_changes(true))
                })
                .with_child(move |_| {
                    Sheet::<MockPlatform>::new(open.clone(), move |_| {
                        let close = open_close.clone();
                        MockFlex::new(FlexProps::default().into_signal())
                            .with_child(|_| MockLabel::new("Picker"))
                            .with_child(move |_| {
                                MockButton::new("Close", move || close.update_if_changes(false))
                            })
                    })
                    .peek_height(280.0)
                    .start_expanded(false)
                    .draggable(true)
                });
            ctx.child(MockWindow::new("Sheet test", body, 400.0, 640.0));
        });

        assert_eq!(*transitions.borrow(), vec![false]);
        assert!(harness.sheet_options().is_none());

        assert!(harness.tap_button("Open"));
        assert_eq!(*transitions.borrow(), vec![false, true]);
        let opts = harness.sheet_options().expect("sheet should be open");
        assert_eq!(opts.peek_height, Some(280.0));
        assert!(!opts.should_start_expanded());
        assert!(opts.draggable);

        // Native dismissal updates `open` exactly once.
        assert!(harness.dismiss_sheet());
        assert_eq!(*transitions.borrow(), vec![false, true, false]);
        assert!(!harness.dismiss_sheet());
        assert_eq!(*transitions.borrow(), vec![false, true, false]);

        // Re-opening and closing explicitly also produces a single false transition.
        assert!(harness.tap_button("Open"));
        assert!(harness.tap_button("Close"));
        assert_eq!(*transitions.borrow(), vec![false, true, false, true, false]);

        // Non-draggable sheets always start expanded even when a peek height is set
        // so content below the peek height stays reachable.
        let non_draggable = crate::widgets::SheetOptions {
            peek_height: Some(120.0),
            start_expanded: Some(false),
            draggable: false,
        };
        assert!(non_draggable.should_start_expanded());
    }

    #[test]
    fn mock_image_vector_switching_tint_and_theme_integration() {
        use crate::widgets::{Theme, ThemeProvider, use_theme};

        const STAR: VectorAsset = VectorAsset {
            name: "kale_icons_star",
            width: 24.0,
            height: 24.0,
            light_bytes: Some(b"<svg viewBox='0 0 24 24'/>"),
            dark_bytes: None,
            light_pdf_bytes: None,
            dark_pdf_bytes: None,
        };
        const STAR_FILLED: VectorAsset = VectorAsset {
            name: "kale_icons_star_filled",
            width: 32.0,
            height: 32.0,
            light_bytes: Some(b"<svg viewBox='0 0 32 32'/>"),
            dark_bytes: None,
            light_pdf_bytes: None,
            dark_pdf_bytes: None,
        };

        let light_accent = Color::rgba(0.11, 0.42, 0.88, 1.0);
        let dark_accent = Color::rgba(0.35, 0.65, 1.0, 1.0);

        let harness = TestHarness::new(|ctx| {
            let starred = ctx.create_signal(false);
            let tinted = ctx.create_signal(true);
            let dark = ctx.create_signal(false);

            let dark_theme = dark.clone();
            ctx.child(ThemeProvider::new(
                move || {
                    let mut t = Theme::default();
                    t.colors.accent = if dark_theme.read() {
                        dark_accent
                    } else {
                        light_accent
                    };
                    t
                },
                move |ctx| {
                    let theme = use_theme(ctx).expect("theme");
                    let star_sig = starred.clone();
                    let star_toggle = starred.clone();
                    let tint_flag = tinted.clone();
                    let tint_toggle = tinted.clone();
                    let dark_toggle = dark.clone();
                    let theme_tint = theme.clone();

                    ctx.child(
                        col()
                            .with_child(move |_| {
                                MockImage::vector(
                                    move || {
                                        if star_sig.read() { STAR_FILLED } else { STAR }
                                    },
                                    Some("Favorite"),
                                )
                                .tint(move || {
                                    if tint_flag.read() {
                                        Some(theme_tint.read().colors.accent)
                                    } else {
                                        None
                                    }
                                })
                                .content_fit(ContentFit::Contain.into_signal())
                            })
                            .with_child(move |_| {
                                MockButton::new("Toggle star", move || {
                                    star_toggle.update(!star_toggle.read());
                                })
                            })
                            .with_child(move |_| {
                                MockButton::new("Toggle tint", move || {
                                    tint_toggle.update(!tint_toggle.read());
                                })
                            })
                            .with_child(move |_| {
                                MockButton::new("Toggle theme", move || {
                                    dark_toggle.update(!dark_toggle.read());
                                })
                            }),
                    );
                },
            ));
        });

        let find_image = |h: &TestHarness| {
            let mut found = None;
            h.root().visit_visible(&mut |v| {
                if found.is_none() && v.borrow().kind == MockKind::Image {
                    found = Some(v.clone());
                }
            });
            found.expect("expected MockImage")
        };

        // Initial state: STAR, light accent tint, intrinsic size 24x24
        {
            let img = find_image(&harness);
            let node = img.borrow();
            assert_eq!(node.vector_asset, Some(STAR));
            assert_eq!(node.detail, "Favorite");
            assert_eq!(node.tint, Some(light_accent));
            assert_eq!(node.content_fit, Some(ContentFit::Contain));
            assert_eq!(node.vector_asset.unwrap().width, 24.0);
        }

        // Reactive vector asset switch
        assert!(harness.tap_button("Toggle star"));
        {
            let img = find_image(&harness);
            let node = img.borrow();
            assert_eq!(node.vector_asset, Some(STAR_FILLED));
            assert_eq!(node.vector_asset.unwrap().width, 32.0);
        }

        // Theme switch updates tint reactively
        assert!(harness.tap_button("Toggle theme"));
        {
            let img = find_image(&harness);
            assert_eq!(img.borrow().tint, Some(dark_accent));
        }

        // Clearing tint sets None (original colors)
        assert!(harness.tap_button("Toggle tint"));
        {
            let img = find_image(&harness);
            assert_eq!(img.borrow().tint, None);
        }
    }

    #[test]
    fn content_bounds_seeds_from_window_and_switches_adaptive_layout_preserving_state() {
        let fetch_count = Rc::new(Cell::new(0usize));
        let bounds_runs = Rc::new(Cell::new(0usize));

        let harness = TestHarness::new({
            let fetch_count = fetch_count.clone();
            let bounds_runs = bounds_runs.clone();
            move |ctx| {
                let folder = ctx.create_signal("Inbox".to_string());
                let selected = ctx.create_signal(Some("msg-1".to_string()));
                let loaded_body = ctx.create_signal(String::new());
                ctx.create_effect({
                    let selected = selected.clone();
                    let loaded_body = loaded_body.clone();
                    let fetch_count = fetch_count.clone();
                    move |_, _| {
                        if let Some(id) = selected.read() {
                            fetch_count.set(fetch_count.get() + 1);
                            loaded_body.update_if_changes(format!("Body for {id}"));
                        }
                    }
                });

                ctx.child(MockWindow::new(
                    "Mail",
                    move |ctx: &mut SetupContext| {
                        let bounds = ctx
                            .use_context(&CONTENT_BOUNDS)
                            .expect("CONTENT_BOUNDS should be provided");
                        ctx.create_effect({
                            let bounds = bounds.clone();
                            let bounds_runs = bounds_runs.clone();
                            move |_, _| {
                                let _ = bounds.read();
                                bounds_runs.set(bounds_runs.get() + 1);
                            }
                        });
                        ctx.child(kale_core::Show::new(
                            move || bounds.read().width >= 960.0,
                            {
                                let folder = folder.clone();
                                let selected = selected.clone();
                                let loaded_body = loaded_body.clone();
                                move || {
                                    let folder = folder.clone();
                                    let selected = selected.clone();
                                    let loaded_body = loaded_body.clone();
                                    Box::new(
                                        col()
                                            .with_child(|_| MockLabel::new("Layout: wide"))
                                            .with_child({
                                                let folder = folder.clone();
                                                move |_| {
                                                    MockLabel::new(move || {
                                                        format!("Folder: {}", folder.read())
                                                    })
                                                }
                                            })
                                            .with_child({
                                                let loaded_body = loaded_body.clone();
                                                move |_| MockLabel::new(move || loaded_body.read())
                                            })
                                            .with_child(move |_| {
                                                MockButton::new("Open Archive", move || {
                                                    folder.update("Archive".to_string());
                                                    selected.update(Some("msg-2".to_string()));
                                                })
                                            }),
                                    )
                                }
                            },
                            move || {
                                let folder = folder.clone();
                                let loaded_body = loaded_body.clone();
                                Box::new(
                                    col()
                                        .with_child(|_| MockLabel::new("Layout: compact"))
                                        .with_child(move |_| {
                                            MockLabel::new(move || {
                                                format!("Folder: {}", folder.read())
                                            })
                                        })
                                        .with_child(move |_| {
                                            MockLabel::new(move || loaded_body.read())
                                        }),
                                )
                            },
                        ));
                    },
                    1180.0,
                    720.0,
                ));
            }
        });

        assert!(harness.has_label("Layout: wide"));
        assert!(harness.has_label("Folder: Inbox"));
        assert!(harness.has_label("Body for msg-1"));
        assert_eq!(fetch_count.get(), 1);
        assert_eq!(bounds_runs.get(), 1);

        assert!(harness.tap_button("Open Archive"));
        harness.tick();
        assert!(harness.has_label("Folder: Archive"));
        assert!(harness.has_label("Body for msg-2"));
        assert_eq!(fetch_count.get(), 2);

        // Resize below the 960 logical-pixel breakpoint.
        harness.set_content_bounds(ContentBounds::new(390.0, 844.0));
        assert!(harness.has_label("Layout: compact"));
        assert!(harness.has_label("Folder: Archive"));
        assert!(harness.has_label("Body for msg-2"));
        assert_eq!(fetch_count.get(), 2);
        assert_eq!(bounds_runs.get(), 2);

        // Identical bounds should not wake subscribers.
        harness.set_content_bounds(ContentBounds::new(390.0, 844.0));
        assert_eq!(bounds_runs.get(), 2);

        // Resize back above the breakpoint.
        harness.set_content_bounds(ContentBounds::new(1180.0, 720.0));
        assert!(harness.has_label("Layout: wide"));
        assert!(harness.has_label("Folder: Archive"));
        assert!(harness.has_label("Body for msg-2"));
        assert_eq!(fetch_count.get(), 2);
        assert_eq!(bounds_runs.get(), 3);
    }

    #[test]
    fn label_selectable_defaults_false_and_updates_reactively() {
        let can_select = Rc::new(RefCell::new(None));
        let can_select_setup = can_select.clone();
        let harness = TestHarness::new(move |ctx| {
            let sig = ctx.create_signal(false);
            *can_select_setup.borrow_mut() = Some(sig.clone());
            ctx.child(
                col()
                    .with_child(|_| MockLabel::new("Plain"))
                    .with_child(|_| MockLabel::new("Always selectable").selectable(true))
                    .with_child(move |_| MockLabel::new("Kale").selectable(sig.clone()))
                    .with_child(|_| {
                        MockLabel::new("Overridden")
                            .selectable(true)
                            .selectable(false)
                    }),
            );
        });

        let mut labels = Vec::new();
        harness.root().visit_visible(&mut |v| {
            if v.borrow().kind == MockKind::Label {
                labels.push(v.clone());
            }
        });
        assert_eq!(labels.len(), 4);
        assert!(!labels[0].borrow().selectable);
        assert!(labels[1].borrow().selectable);
        assert!(!labels[2].borrow().selectable);
        assert!(!labels[3].borrow().selectable);

        can_select.borrow().as_ref().unwrap().update(true);
        harness.tick();
        assert!(labels[2].borrow().selectable);

        can_select.borrow().as_ref().unwrap().update(false);
        harness.tick();
        assert!(!labels[2].borrow().selectable);
    }

    #[test]
    fn navigation_stack_route_options_bind_actions_and_dispose_on_pop() {
        use crate::widgets::{NavBarAction, NavRouteOptions};
        use std::cell::Cell;

        #[derive(Clone, Copy)]
        enum Route {
            Inbox,
            Reader,
        }

        const MENU_ICON: VectorAsset = VectorAsset {
            name: "icon_menu",
            width: 24.0,
            height: 24.0,
            light_bytes: Some(b"<svg/>"),
            dark_bytes: None,
            light_pdf_bytes: None,
            dark_pdf_bytes: None,
        };

        let folder = Rc::new(RefCell::new(None));
        let folder_setup = folder.clone();
        let can_refresh = Rc::new(RefCell::new(None));
        let can_refresh_setup = can_refresh.clone();
        let reader_title = Rc::new(RefCell::new(None));
        let reader_title_setup = reader_title.clone();
        let nav_handle = Rc::new(RefCell::new(None));
        let nav_setup = nav_handle.clone();

        let folders_taps = Rc::new(Cell::new(0usize));
        let refresh_taps = Rc::new(Cell::new(0usize));
        let reader_title_reads = Rc::new(Cell::new(0usize));

        let harness = TestHarness::new({
            let folders_taps = folders_taps.clone();
            let refresh_taps = refresh_taps.clone();
            let reader_title_reads = reader_title_reads.clone();
            move |ctx| {
                let folder_sig = ctx.create_signal(String::from("Inbox"));
                let refresh_sig = ctx.create_signal(true);
                let reader_sig = ctx.create_signal(String::from("Message"));
                let nav = NavStack::new(ctx, Route::Inbox);
                *folder_setup.borrow_mut() = Some(folder_sig.clone());
                *can_refresh_setup.borrow_mut() = Some(refresh_sig.clone());
                *reader_title_setup.borrow_mut() = Some(reader_sig.clone());
                *nav_setup.borrow_mut() = Some(nav.clone());

                ctx.child(
                    NavigationStack::<MockPlatform, Route>::new(
                        nav.clone(),
                        |route| match *route {
                            Route::Inbox => Box::new(MockLabel::new("Inbox body")),
                            Route::Reader => Box::new(MockLabel::new("Reader body")),
                        },
                    )
                    .route_options(move |route| match route {
                        Route::Inbox => NavRouteOptions::new(folder_sig.clone())
                            .leading(
                                NavBarAction::new("Folders", {
                                    let taps = folders_taps.clone();
                                    move || taps.set(taps.get() + 1)
                                })
                                .icon(MENU_ICON.into_signal())
                                .accessibility_label("Open folders"),
                            )
                            .trailing(
                                NavBarAction::new("Refresh", {
                                    let taps = refresh_taps.clone();
                                    move || taps.set(taps.get() + 1)
                                })
                                .enabled(refresh_sig.clone()),
                            ),
                        Route::Reader => NavRouteOptions::new({
                            let reader_sig = reader_sig.clone();
                            let reads = reader_title_reads.clone();
                            move || {
                                reads.set(reads.get() + 1);
                                reader_sig.read()
                            }
                        }),
                    }),
                );
            }
        });

        let find_nav = || {
            let mut found = None;
            harness.root().visit_visible(&mut |v| {
                if v.borrow().kind == MockKind::NavigationStack {
                    found = Some(v.clone());
                }
            });
            found.expect("NavigationStack node")
        };

        let find_button = |title: &str| {
            let mut found = None;
            harness.root().visit_visible(&mut |v| {
                let node = v.borrow();
                if node.kind == MockKind::Button && node.text == title {
                    found = Some(v.clone());
                }
            });
            found
        };

        // Root route: reactive title, leading icon + a11y label, trailing enabled action, no Back.
        assert_eq!(find_nav().borrow().text, "Inbox");
        assert!(find_button("Back").is_none());

        let folders_btn = find_button("Folders").expect("Folders button");
        assert_eq!(folders_btn.borrow().vector_asset, Some(MENU_ICON));
        assert_eq!(
            folders_btn
                .borrow()
                .accessibility
                .as_ref()
                .and_then(|a| a.label.as_deref()),
            Some("Open folders")
        );
        assert!(harness.tap_button("Folders"));
        assert_eq!(folders_taps.get(), 1);

        // Trailing action defaults accessibility label to title and respects enabled signal.
        let refresh_btn = find_button("Refresh").expect("Refresh button");
        assert_eq!(
            refresh_btn
                .borrow()
                .accessibility
                .as_ref()
                .and_then(|a| a.label.as_deref()),
            Some("Refresh")
        );
        assert!(harness.tap_button("Refresh"));
        assert_eq!(refresh_taps.get(), 1);

        can_refresh.borrow().as_ref().unwrap().update(false);
        harness.tick();
        assert!(!refresh_btn.borrow().enabled);
        assert!(!harness.tap_button("Refresh"));
        assert_eq!(refresh_taps.get(), 1);

        // The reactive title updates in place.
        folder.borrow().as_ref().unwrap().update("Archive");
        harness.tick();
        assert_eq!(find_nav().borrow().text, "Archive");

        // Push Reader route: Back button appears, root bar actions hide, title updates.
        nav_handle.borrow().as_ref().unwrap().push(Route::Reader);
        harness.tick();
        assert_eq!(find_nav().borrow().text, "Message");
        assert!(harness.has_label("Reader body"));
        assert!(find_button("Folders").is_none());
        assert!(find_button("Back").is_some());
        let reads_before_pop = reader_title_reads.get();
        assert!(reads_before_pop >= 1);

        // Tap native Back button -> pops back to Inbox and disposes Reader's title effect.
        assert!(harness.tap_button("Back"));
        harness.tick();
        assert_eq!(find_nav().borrow().text, "Archive");
        assert!(harness.has_label("Inbox body"));
        assert!(find_button("Folders").is_some());

        reader_title
            .borrow()
            .as_ref()
            .unwrap()
            .update("Updated after pop");
        harness.tick();
        assert_eq!(reader_title_reads.get(), reads_before_pop);
    }

    #[test]
    fn navigation_stack_static_title_mounts_bar_and_back_on_push_and_pop() {
        use crate::widgets::NavStack;

        let nav_handle = Rc::new(RefCell::new(None));
        let nav_setup = nav_handle.clone();

        let harness = TestHarness::new(move |ctx| {
            let nav = NavStack::new(ctx, "Inbox");
            *nav_setup.borrow_mut() = Some(nav.clone());
            ctx.child(
                NavigationStack::<MockPlatform, &'static str>::new(nav, |route| {
                    Box::new(MockLabel::new(format!("Body: {}", *route)))
                })
                .title(|route| route.to_string()),
            );
        });

        let nav = nav_handle.take().unwrap();
        let find_nav = || {
            let mut found = None;
            harness.root().visit_visible(&mut |v| {
                if v.borrow().kind == MockKind::NavigationStack {
                    found = Some(v.clone());
                }
            });
            found.expect("NavigationStack node")
        };

        let find_button = |title: &str| {
            let mut found = None;
            harness.root().visit_visible(&mut |v| {
                let node = v.borrow();
                if node.kind == MockKind::Button && node.text == title {
                    found = Some(v.clone());
                }
            });
            found
        };

        // Root route mounts its static title label with no Back button.
        assert_eq!(find_nav().borrow().text, "Inbox");
        assert!(harness.has_label("Inbox"));
        assert!(harness.has_label("Body: Inbox"));
        assert!(find_button("Back").is_none());

        // Pushing a route updates the mounted title label and shows Back.
        nav.push("Message");
        harness.tick();
        assert_eq!(find_nav().borrow().text, "Message");
        assert!(harness.has_label("Message"));
        assert!(!harness.has_label("Inbox"));
        assert!(harness.has_label("Body: Message"));
        assert!(find_button("Back").is_some());

        // Tapping Back pops to root and removes the Back button.
        assert!(harness.tap_button("Back"));
        assert_eq!(find_nav().borrow().text, "Inbox");
        assert!(harness.has_label("Inbox"));
        assert!(!harness.has_label("Message"));
        assert!(harness.has_label("Body: Inbox"));
        assert!(find_button("Back").is_none());

        // Programmatic pop also restores root title and hides Back.
        nav.push("Message");
        harness.tick();
        assert!(harness.has_label("Message"));
        assert!(find_button("Back").is_some());
        assert!(nav.pop().is_some());
        harness.tick();
        assert_eq!(find_nav().borrow().text, "Inbox");
        assert!(harness.has_label("Inbox"));
        assert!(find_button("Back").is_none());
    }

    #[test]
    fn navigation_stack_without_title_or_options_remains_barless() {
        use crate::widgets::NavStack;

        let nav_handle = Rc::new(RefCell::new(None));
        let nav_setup = nav_handle.clone();

        let harness = TestHarness::new(move |ctx| {
            let nav = NavStack::new(ctx, "Inbox");
            *nav_setup.borrow_mut() = Some(nav.clone());
            ctx.child(NavigationStack::<MockPlatform, &'static str>::new(
                nav,
                |route| Box::new(MockLabel::new(format!("Body: {}", *route))),
            ));
        });

        let nav = nav_handle.take().unwrap();
        assert_eq!(harness.find_label_text(), ["Body: Inbox"]);
        assert!(!harness.tap_button("Back"));

        nav.push("Message");
        harness.tick();
        assert_eq!(harness.find_label_text(), ["Body: Message"]);
        assert!(!harness.tap_button("Back"));

        assert!(nav.pop().is_some());
        harness.tick();
        assert_eq!(harness.find_label_text(), ["Body: Inbox"]);
    }

    #[test]
    fn navigation_stack_explicit_empty_title_mounts_bar_and_back_button() {
        use crate::widgets::NavStack;

        let nav_handle = Rc::new(RefCell::new(None));
        let nav_setup = nav_handle.clone();

        let harness = TestHarness::new(move |ctx| {
            let nav = NavStack::new(ctx, "Inbox");
            *nav_setup.borrow_mut() = Some(nav.clone());
            ctx.child(
                NavigationStack::<MockPlatform, &'static str>::new(nav, |route| {
                    Box::new(MockLabel::new(format!("Body: {}", *route)))
                })
                .title(|_| String::new()),
            );
        });

        let nav = nav_handle.take().unwrap();
        // Explicit empty title still mounts the bar label (with empty text).
        assert_eq!(harness.find_label_text(), ["", "Body: Inbox"]);
        assert!(!harness.tap_button("Back"));

        // Pushed route mounts the Back button even with an empty title.
        nav.push("Message");
        harness.tick();
        assert_eq!(harness.find_label_text(), ["", "Body: Message"]);
        assert!(harness.tap_button("Back"));
        assert_eq!(harness.find_label_text(), ["", "Body: Inbox"]);
        assert!(!harness.tap_button("Back"));
    }

    #[test]
    fn navigation_stack_route_options_takes_precedence_over_title() {
        use crate::widgets::{NavBarAction, NavRouteOptions, NavStack};

        for options_first in [false, true] {
            let nav_handle: Rc<RefCell<Option<NavStack<&'static str>>>> =
                Rc::new(RefCell::new(None));
            let nav_setup = nav_handle.clone();
            let action_taps = Rc::new(Cell::new(0usize));
            let action_taps_setup = action_taps.clone();

            let harness = TestHarness::new(move |ctx| {
                let nav = NavStack::new(ctx, "Inbox");
                *nav_setup.borrow_mut() = Some(nav.clone());
                let stack = NavigationStack::<MockPlatform, &'static str>::new(nav, |route| {
                    Box::new(MockLabel::new(format!("Body: {}", *route)))
                });
                let make_options = move |route: &&'static str| {
                    let taps = action_taps_setup.clone();
                    NavRouteOptions::new(format!("Options: {route}")).trailing(NavBarAction::new(
                        "Compose",
                        move || {
                            taps.set(taps.get() + 1);
                        },
                    ))
                };
                let stack = if options_first {
                    stack
                        .route_options(make_options)
                        .title(|route| format!("Title: {route}"))
                } else {
                    stack
                        .title(|route| format!("Title: {route}"))
                        .route_options(make_options)
                };
                ctx.child(stack);
            });

            assert!(harness.has_label("Options: Inbox"));
            assert!(!harness.has_label("Title: Inbox"));
            assert!(harness.tap_button("Compose"));
            assert_eq!(action_taps.get(), 1);

            nav_handle.borrow().as_ref().unwrap().push("Message");
            harness.tick();
            assert!(harness.has_label("Options: Message"));
            assert!(!harness.has_label("Title: Message"));
            assert!(harness.tap_button("Back"));
            assert!(harness.has_label("Options: Inbox"));
        }
    }

    #[test]
    fn canvas_tracks_signals_and_invalidates_on_change() {
        use crate::widgets::{Point, Rect};

        let progress_handle: Rc<RefCell<Option<StoredSignal<f32>>>> = Rc::new(RefCell::new(None));
        let progress_out = progress_handle.clone();

        let harness = TestHarness::new(move |ctx| {
            let progress = ctx.create_signal(0.25f32);
            *progress_out.borrow_mut() = Some(progress.clone());
            ctx.child(MockCanvas::new(move |dc, size| {
                let p = progress.read();
                dc.fill_rect(
                    Rect::new(0.0, 0.0, size.width * p, size.height),
                    Color::Accent,
                );
                dc.draw_line(
                    Point::new(0.0, 0.0),
                    Point::new(size.width, size.height),
                    Color::Label,
                    &crate::widgets::StrokeStyle::new(2.0),
                );
            }));
        });

        let mut canvas = None;
        harness.root().visit_visible(&mut |v| {
            if v.borrow().kind == MockKind::Canvas {
                canvas = Some(v.clone());
            }
        });
        let canvas = canvas.expect("canvas view");

        let commands = canvas.draw_canvas(CanvasSize::new(200.0, 100.0));
        assert_eq!(commands.len(), 2);
        assert_eq!(
            commands[0],
            DrawCommand::FillRect {
                rect: Rect::new(0.0, 0.0, 50.0, 100.0),
                color: Color::Accent,
            }
        );
        assert_eq!(canvas.borrow().canvas_invalidations, 0);

        progress_handle.borrow().as_ref().unwrap().update(0.75f32);
        harness.tick();
        assert_eq!(canvas.borrow().canvas_invalidations, 1);

        let commands = canvas.draw_canvas(CanvasSize::new(200.0, 100.0));
        assert_eq!(
            commands[0],
            DrawCommand::FillRect {
                rect: Rect::new(0.0, 0.0, 150.0, 100.0),
                color: Color::Accent,
            }
        );
    }

    #[test]
    fn navigation_drawer_isolates_content_and_prioritizes_back_over_nav_stack() {
        use crate::widgets::{NavRouteOptions, NavStack};

        #[derive(Clone, Copy, PartialEq, Eq)]
        enum Route {
            Inbox,
            Reader,
        }

        let nav_handle: Rc<RefCell<Option<NavStack<Route>>>> = Rc::new(RefCell::new(None));
        let drawer_open: Rc<RefCell<Option<StoredSignal<bool>>>> = Rc::new(RefCell::new(None));
        let active_folder: Rc<RefCell<Option<StoredSignal<&'static str>>>> =
            Rc::new(RefCell::new(None));

        let harness = TestHarness::new({
            let nav_handle = nav_handle.clone();
            let drawer_open = drawer_open.clone();
            let active_folder = active_folder.clone();
            move |ctx| {
                let nav = NavStack::new(ctx, Route::Inbox);
                let open = ctx.create_signal(false);
                let folder = ctx.create_signal("Inbox");
                *nav_handle.borrow_mut() = Some(nav.clone());
                *drawer_open.borrow_mut() = Some(open.clone());
                *active_folder.borrow_mut() = Some(folder.clone());

                let open_for_drawer = open.clone();
                let folder_for_drawer = folder.clone();
                let open_for_bar = open.clone();
                let nav_for_body = nav.clone();

                ctx.child(
                    NavigationDrawer::<MockPlatform>::new(
                        open,
                        move |_| {
                            let folder_inbox = folder_for_drawer.clone();
                            let folder_archive = folder_for_drawer.clone();
                            let close_archive = open_for_drawer.clone();
                            MockFlex::new(crate::widgets::FlexProps::default().into_signal())
                                .with_child(move |_| {
                                    let active = folder_inbox.clone();
                                    MockPressable::new(|_| MockLabel::new("Inbox"), || {})
                                        .selected(move || active.read() == "Inbox")
                                })
                                .with_child(move |_| {
                                    let active = folder_archive.clone();
                                    let choose = folder_archive.clone();
                                    MockPressable::new(
                                        |_| MockLabel::new("Archive"),
                                        move || {
                                            choose.update("Archive");
                                            close_archive.update_if_changes(false);
                                        },
                                    )
                                    .selected(move || active.read() == "Archive")
                                })
                        },
                        move |_| {
                            NavigationStack::<MockPlatform, Route>::new(
                                nav_for_body.clone(),
                                |route| match *route {
                                    Route::Inbox => Box::new(MockLabel::new("Inbox list")),
                                    Route::Reader => Box::new(MockLabel::new("Message reader")),
                                },
                            )
                            .route_options(move |route| match route {
                                Route::Inbox => NavRouteOptions::new("Inbox").leading(
                                    NavBarAction::new("Folders", {
                                        let open = open_for_bar.clone();
                                        move || open.update_if_changes(true)
                                    }),
                                ),
                                Route::Reader => NavRouteOptions::new("Message"),
                            })
                        },
                    )
                    .drawer_width(280.0),
                );
            }
        });

        assert!(!harness.is_drawer_open());
        assert_eq!(harness.drawer_width(), Some(280.0));
        assert!(harness.has_label("Inbox list"));
        assert!(!harness.has_label("Archive"));

        // Open drawer from toolbar button -> isolates background content and exposes selected folder.
        assert!(harness.tap_button("Folders"));
        assert!(harness.is_drawer_open());
        assert!(harness.has_label("Archive"));
        assert!(!harness.has_label("Inbox list"));

        // Selecting a folder updates app state and closes the drawer.
        assert!(harness.tap_pressable("Archive"));
        assert!(!harness.is_drawer_open());
        assert_eq!(active_folder.borrow().as_ref().unwrap().read(), "Archive");
        assert!(harness.has_label("Inbox list"));

        // Push Reader route, open drawer, then press Back -> closes drawer BEFORE popping Reader.
        nav_handle.borrow().as_ref().unwrap().push(Route::Reader);
        harness.tick();
        assert!(harness.has_label("Message reader"));

        drawer_open.borrow().as_ref().unwrap().update(true);
        harness.tick();
        assert!(harness.is_drawer_open());

        assert!(harness.press_back());
        assert!(!harness.is_drawer_open());
        assert!(harness.has_label("Message reader"));

        // Pressing Back again now pops Reader back to Inbox.
        assert!(harness.press_back());
        assert!(harness.has_label("Inbox list"));
    }

    #[test]
    fn deprecated_platform_register_back_handler_remains_compatible() {
        #[allow(deprecated)]
        <MockPlatform as Platform>::register_back_handler(|| true);

        let nav_slot = Rc::new(RefCell::new(None));
        let nav_setup = nav_slot.clone();
        let harness = TestHarness::new(move |ctx| {
            let nav = NavStack::new(ctx, 0usize);
            *nav_setup.borrow_mut() = Some(nav.clone());
            ctx.child(
                NavigationStack::<MockPlatform, usize>::new(nav, |route| {
                    let text = format!("Route {}", *route);
                    Box::new(move |ctx: &mut SetupContext| {
                        ctx.child(MockLabel::new(text));
                    })
                })
                .route_options(|route| {
                    crate::widgets::NavRouteOptions::new(format!("Screen {route}"))
                }),
            );
        });
        nav_slot.borrow().as_ref().unwrap().push(1);
        harness.tick();
        assert!(harness.has_label("Route 1"));
        assert!(harness.press_back());
        assert!(harness.has_label("Route 0"));
        assert!(!harness.press_back());
    }

    #[test]
    fn navigation_drawer_prioritizes_back_over_later_mounted_nested_stack() {
        use crate::widgets::{NavRouteOptions, NavStack};

        #[derive(Clone, Copy, PartialEq, Eq)]
        enum OuterRoute {
            Root,
            NestedHost,
        }

        #[derive(Clone, Copy, PartialEq, Eq)]
        enum InnerRoute {
            Start,
            Detail,
        }

        let outer_nav_slot: Rc<RefCell<Option<NavStack<OuterRoute>>>> = Rc::new(RefCell::new(None));
        let inner_nav_slot: Rc<RefCell<Option<NavStack<InnerRoute>>>> = Rc::new(RefCell::new(None));
        let drawer_open_slot: Rc<RefCell<Option<StoredSignal<bool>>>> = Rc::new(RefCell::new(None));

        let harness = TestHarness::new({
            let outer_nav_slot = outer_nav_slot.clone();
            let inner_nav_slot = inner_nav_slot.clone();
            let drawer_open_slot = drawer_open_slot.clone();
            move |ctx| {
                let outer_nav = NavStack::new(ctx, OuterRoute::Root);
                let open = ctx.create_signal(false);
                *outer_nav_slot.borrow_mut() = Some(outer_nav.clone());
                *drawer_open_slot.borrow_mut() = Some(open.clone());

                let inner_nav_slot = inner_nav_slot.clone();
                ctx.child(NavigationDrawer::<MockPlatform>::new(
                    open,
                    |_| MockLabel::new("Drawer pane"),
                    move |_| {
                        NavigationStack::<MockPlatform, OuterRoute>::new(
                            outer_nav.clone(),
                            move |route| match *route {
                                OuterRoute::Root => Box::new(MockLabel::new("Outer root")),
                                OuterRoute::NestedHost => {
                                    let inner_nav_slot = inner_nav_slot.clone();
                                    Box::new(move |ctx: &mut SetupContext| {
                                        let inner_nav = NavStack::new(ctx, InnerRoute::Start);
                                        *inner_nav_slot.borrow_mut() = Some(inner_nav.clone());
                                        ctx.child(
                                            NavigationStack::<MockPlatform, InnerRoute>::new(
                                                inner_nav,
                                                |r| match *r {
                                                    InnerRoute::Start => {
                                                        Box::new(MockLabel::new("Inner start"))
                                                    }
                                                    InnerRoute::Detail => {
                                                        Box::new(MockLabel::new("Inner detail"))
                                                    }
                                                },
                                            )
                                            .route_options(|r| match r {
                                                InnerRoute::Start => NavRouteOptions::new("Start"),
                                                InnerRoute::Detail => {
                                                    NavRouteOptions::new("Detail")
                                                }
                                            }),
                                        );
                                    })
                                }
                            },
                        )
                    },
                ));
            }
        });

        // Push a route that dynamically mounts a nested NavigationStack AFTER the drawer.
        outer_nav_slot
            .borrow()
            .as_ref()
            .unwrap()
            .push(OuterRoute::NestedHost);
        harness.tick();
        inner_nav_slot
            .borrow()
            .as_ref()
            .unwrap()
            .push(InnerRoute::Detail);
        harness.tick();
        assert!(harness.has_label("Inner detail"));

        // Open drawer while the late-mounted inner stack can pop.
        drawer_open_slot.borrow().as_ref().unwrap().update(true);
        harness.tick();
        assert!(harness.is_drawer_open());

        // Back must close the drawer first without popping the inner stack.
        assert!(harness.press_back());
        assert!(!harness.is_drawer_open());
        assert!(harness.has_label("Inner detail"));

        // Next Back pops the inner stack.
        assert!(harness.press_back());
        assert!(harness.has_label("Inner start"));
    }

    #[test]
    fn secure_input_tracks_focus_submit_reveal_and_theme() {
        use crate::widgets::{Theme, ThemeProvider};
        let mut state = None;
        let submissions = Rc::new(Cell::new(0));
        let count = submissions.clone();
        let harness = TestHarness::new(|ctx| {
            let editor = TextEditor::new(ctx, "sample");
            let other = TextEditor::new(ctx, "");
            let focus = FocusHandle::new(ctx);
            let revealed = ctx.create_signal(false);
            let enabled = ctx.create_signal(true);
            let theme = ctx.create_signal(Theme::default());
            state = Some((
                editor.clone(),
                focus.clone(),
                revealed.clone(),
                enabled.clone(),
                theme.clone(),
            ));
            ctx.child(ThemeProvider::new(theme, move |_| {
                col()
                    .with_child(move |_| {
                        MockSecureInput::new(editor)
                            .focus(focus)
                            .enabled(enabled)
                            .revealed(revealed)
                            .return_key(ReturnKey::Go, move || count.set(count.get() + 1))
                    })
                    .with_child(move |_| {
                        MockSecureInput::new(other)
                            .color(Color::Accent.into_signal())
                            .placeholder_color(Color::Accent.into_signal())
                    })
            }));
        });
        let (editor, focus, revealed, enabled, theme) = state.unwrap();
        let column = harness.root().borrow().children[0].1.clone();
        let field = column.borrow().children[0].1.clone();
        let explicit = column.borrow().children[1].1.clone();
        assert!(!field.borrow().revealed);
        assert_eq!(field.borrow().color, Some(theme.read().colors.text_primary));
        assert_eq!(
            field.borrow().placeholder_color,
            Some(theme.read().colors.text_secondary)
        );
        focus.request_focus();
        harness.tick();
        assert!(focus.is_focused().read());
        editor.set_selection(1..4);
        harness.tick();
        let revision = editor.revision();
        let selection = editor.selection();
        for show in [true, false] {
            revealed.update(show);
            harness.tick();
            assert_eq!(field.borrow().revealed, show);
            assert!(focus.is_focused().read());
            assert_eq!(editor.text(), "sample");
            assert_eq!(editor.selection(), selection);
            assert_eq!(editor.revision(), revision);
        }
        let mut next = theme.read();
        next.colors.text_primary = Color::rgba(0.1, 0.2, 0.3, 1.0);
        next.colors.text_secondary = Color::rgba(0.4, 0.5, 0.6, 1.0);
        theme.update(next);
        harness.tick();
        assert_eq!(field.borrow().color, Some(theme.read().colors.text_primary));
        assert_eq!(
            field.borrow().placeholder_color,
            Some(theme.read().colors.text_secondary)
        );
        assert_eq!(explicit.borrow().color, Some(Color::Accent));
        assert_eq!(explicit.borrow().placeholder_color, Some(Color::Accent));
        assert!(harness.submit_text());
        enabled.update(false);
        harness.tick();
        assert!(!focus.is_focused().read());
        assert!(!harness.submit_text());
        assert_eq!(submissions.get(), 1);
        assert!(!field.borrow().enabled);
        assert!(harness.type_text("x"));
        assert_eq!(editor.text(), "sample");
        focus.request_focus();
        harness.tick();
        assert!(!focus.is_focused().read());
    }

    #[test]
    fn shortcuts_respect_text_focus_and_lifo_cleanup() {
        use crate::widgets::{Key, register_shortcut};
        let search_focus_slot = Rc::new(RefCell::new(None::<FocusHandle>));
        let search_focus_init = search_focus_slot.clone();
        let show_overlay_slot = Rc::new(RefCell::new(None::<StoredSignal<bool>>));
        let show_overlay_init = show_overlay_slot.clone();
        let events = Rc::new(RefCell::new(Vec::<&'static str>::new()));
        let events_outer = events.clone();

        let harness = TestHarness::new(move |ctx| {
            let editor = TextEditor::new(ctx, "");
            let focus = FocusHandle::new(ctx);
            *search_focus_init.borrow_mut() = Some(focus.clone());
            let show_overlay = ctx.create_signal(false);
            *show_overlay_init.borrow_mut() = Some(show_overlay.clone());

            let focus_for_k = focus.clone();
            let ev_k = events_outer.clone();
            register_shortcut(ctx, KeyShortcut::primary(Key::Char('k')), move || {
                ev_k.borrow_mut().push("primary+k");
                focus_for_k.request_focus();
                true
            });

            let focus_for_slash = focus.clone();
            let ev_slash = events_outer.clone();
            register_shortcut(ctx, KeyShortcut::plain(Key::Char('/')), move || {
                ev_slash.borrow_mut().push("slash");
                focus_for_slash.request_focus();
                true
            });

            let focus_for_esc = focus.clone();
            let ev_esc = events_outer.clone();
            register_shortcut(ctx, KeyShortcut::plain(Key::Escape), move || {
                if focus_for_esc.is_focused().read() {
                    ev_esc.borrow_mut().push("outer-esc");
                    focus_for_esc.blur();
                    true
                } else {
                    false
                }
            });

            let ev_submit = events_outer.clone();
            let focus_submit = focus.clone();
            ctx.child(
                col()
                    .with_child(move |_| {
                        MockTextInput::new(editor)
                            .single_line(true)
                            .focus(focus)
                            .return_key(ReturnKey::Search, move || {
                                ev_submit.borrow_mut().push("submit");
                                focus_submit.blur();
                            })
                    })
                    .with_child(move |_| {
                        let ev_overlay = events_outer.clone();
                        let show_for_close = show_overlay.clone();
                        kale_core::Show::new(
                            move || show_overlay.read(),
                            move || {
                                let ev = ev_overlay.clone();
                                let close = show_for_close.clone();
                                Box::new(move |ctx: &mut SetupContext| {
                                    register_shortcut(
                                        ctx,
                                        KeyShortcut::plain(Key::Escape),
                                        move || {
                                            ev.borrow_mut().push("overlay-esc");
                                            close.update(false);
                                            true
                                        },
                                    );
                                    ctx.child(MockLabel::new("Overlay"));
                                })
                            },
                            || Box::new(()),
                        )
                    }),
            );
        });

        let focus = search_focus_slot.borrow().clone().unwrap();
        assert!(!focus.is_focused().read());

        // Bare '/' works when text input is not focused and focuses it.
        assert!(harness.press_shortcut(KeyShortcut::plain(Key::Char('/'))));
        assert!(focus.is_focused().read());
        assert_eq!(*events.borrow(), vec!["slash"]);

        // Bare '/' is ignored while text input is focused, whereas Primary+K still fires.
        events.borrow_mut().clear();
        assert!(!harness.press_shortcut(KeyShortcut::plain(Key::Char('/'))));
        assert!(harness.press_shortcut(KeyShortcut::primary(Key::Char('k'))));
        assert_eq!(*events.borrow(), vec!["primary+k"]);

        // Overlay Escape takes LIFO priority over outer Escape, and cleans up on unmount.
        events.borrow_mut().clear();
        show_overlay_slot.borrow().as_ref().unwrap().update(true);
        harness.tick();
        assert!(harness.press_shortcut(KeyShortcut::plain(Key::Escape)));
        assert_eq!(*events.borrow(), vec!["overlay-esc"]);
        assert!(focus.is_focused().read());

        // Now that overlay unmounted, Escape reaches outer handler and blurs search.
        events.borrow_mut().clear();
        assert!(harness.press_shortcut(KeyShortcut::plain(Key::Escape)));
        assert_eq!(*events.borrow(), vec!["outer-esc"]);
        assert!(!focus.is_focused().read());

        // ReturnKey::Search submit triggers callback and blurs.
        events.borrow_mut().clear();
        focus.request_focus();
        harness.tick();
        assert!(focus.is_focused().read());
        assert!(harness.submit_text());
        assert_eq!(*events.borrow(), vec!["submit"]);
        assert!(!focus.is_focused().read());
    }

    #[test]
    fn shortcuts_skip_inactive_tabs_and_covered_navigation_pages() {
        use crate::widgets::{Key, register_shortcut};

        #[derive(Clone, Copy)]
        enum Page {
            Root,
            Detail,
        }

        let selected_slot = Rc::new(RefCell::new(None::<StoredSignal<usize>>));
        let selected_init = selected_slot.clone();
        let nav_slot = Rc::new(RefCell::new(None::<NavStack<Page>>));
        let nav_init = nav_slot.clone();
        let hits = Rc::new(RefCell::new(Vec::<&'static str>::new()));
        let hits_setup = hits.clone();

        let harness = TestHarness::new(move |ctx| {
            let selected = ctx.create_signal(0usize);
            *selected_init.borrow_mut() = Some(selected.clone());
            let nav = NavStack::new(ctx, Page::Root);
            *nav_init.borrow_mut() = Some(nav.clone());

            let hits_a = hits_setup.clone();
            let hits_b = hits_setup.clone();
            let nav_a = nav.clone();
            ctx.child(
                TabView::<MockPlatform>::new(selected)
                    .tab("Tab A", move |ctx: &mut SetupContext| {
                        let hits_root = hits_a.clone();
                        let hits_detail = hits_a.clone();
                        ctx.child(NavigationStack::<MockPlatform, _>::new(
                            nav_a,
                            move |route| match *route {
                                Page::Root => {
                                    let h = hits_root.clone();
                                    let h_esc = hits_root.clone();
                                    Box::new(move |ctx: &mut SetupContext| {
                                        register_shortcut(
                                            ctx,
                                            KeyShortcut::primary(Key::Char('k')),
                                            move || {
                                                h.borrow_mut().push("tab-a-root-k");
                                                true
                                            },
                                        );
                                        register_shortcut(
                                            ctx,
                                            KeyShortcut::plain(Key::Escape),
                                            move || {
                                                h_esc.borrow_mut().push("tab-a-root-esc");
                                                true
                                            },
                                        );
                                        ctx.child(MockLabel::new("Root"));
                                    })
                                }
                                Page::Detail => {
                                    let h = hits_detail.clone();
                                    Box::new(move |ctx: &mut SetupContext| {
                                        register_shortcut(
                                            ctx,
                                            KeyShortcut::plain(Key::Escape),
                                            move || {
                                                h.borrow_mut().push("tab-a-detail-esc-declined");
                                                false
                                            },
                                        );
                                        ctx.child(MockLabel::new("Detail"));
                                    })
                                }
                            },
                        ));
                    })
                    .tab("Tab B", move |ctx: &mut SetupContext| {
                        let h = hits_b.clone();
                        register_shortcut(ctx, KeyShortcut::primary(Key::Char('k')), move || {
                            h.borrow_mut().push("tab-b-k");
                            true
                        });
                        ctx.child(MockLabel::new("Tab B"));
                    }),
            );
        });

        // Tab A (index 0) is selected: Tab B's later-registered Primary+K must NOT run.
        assert!(harness.press_shortcut(KeyShortcut::primary(Key::Char('k'))));
        assert_eq!(*hits.borrow(), vec!["tab-a-root-k"]);

        // Push Detail on Tab A: Detail declines Escape, and covered Root must NOT handle it.
        hits.borrow_mut().clear();
        nav_slot.borrow().as_ref().unwrap().push(Page::Detail);
        harness.tick();
        assert!(!harness.press_shortcut(KeyShortcut::plain(Key::Escape)));
        assert_eq!(*hits.borrow(), vec!["tab-a-detail-esc-declined"]);
        assert!(!harness.press_shortcut(KeyShortcut::primary(Key::Char('k'))));

        // Switch to Tab B (index 1): Tab B's Primary+K runs, Tab A stays inactive.
        hits.borrow_mut().clear();
        selected_slot.borrow().as_ref().unwrap().update(1usize);
        harness.tick();
        assert!(harness.press_shortcut(KeyShortcut::primary(Key::Char('k'))));
        assert_eq!(*hits.borrow(), vec!["tab-b-k"]);
        assert!(!harness.press_shortcut(KeyShortcut::plain(Key::Escape)));

        // Switch back to Tab A and pop Detail: Root's shortcuts become active again.
        hits.borrow_mut().clear();
        selected_slot.borrow().as_ref().unwrap().update(0usize);
        nav_slot.borrow().as_ref().unwrap().pop();
        harness.tick();
        assert!(harness.press_shortcut(KeyShortcut::primary(Key::Char('k'))));
        assert!(harness.press_shortcut(KeyShortcut::plain(Key::Escape)));
        assert_eq!(*hits.borrow(), vec!["tab-a-root-k", "tab-a-root-esc"]);
    }

    #[test]
    fn toast_queue_action_and_dismiss() {
        use crate::widgets::{Toast, ToastDuration, use_toast};

        let events = Rc::new(RefCell::new(Vec::<String>::new()));
        let controller_slot: Rc<RefCell<Option<ToastController>>> = Rc::new(RefCell::new(None));

        let harness = TestHarness::new({
            let controller_slot = controller_slot.clone();
            move |ctx| {
                ctx.child(MockWindow::new(
                    "Toast Test",
                    {
                        let controller_slot = controller_slot.clone();
                        move |ctx: &mut SetupContext| {
                            let controller = use_toast(ctx).expect("Window should provide TOAST");
                            *controller_slot.borrow_mut() = Some(controller);
                            ctx.child(MockLabel::new("Body"));
                        }
                    },
                    400.0,
                    300.0,
                ));
            }
        });

        let controller = controller_slot.borrow().clone().unwrap();
        assert_eq!(harness.active_toast(), None);

        // Queue two toasts.
        let id1 = controller.show(
            Toast::new("Saved")
                .duration(ToastDuration::Short)
                .on_dismiss({
                    let events = events.clone();
                    move || events.borrow_mut().push("dismiss-1".into())
                }),
        );
        let _id2 = controller.show(
            Toast::new("Deleted")
                .duration(ToastDuration::Long)
                .action("Undo", {
                    let events = events.clone();
                    let controller = controller.clone();
                    move || {
                        events.borrow_mut().push("undo".into());
                        controller.show(Toast::new("Restored"));
                    }
                })
                .on_dismiss({
                    let events = events.clone();
                    move || events.borrow_mut().push("dismiss-2".into())
                }),
        );
        harness.tick();

        assert_eq!(harness.active_toast(), Some(("Saved".into(), None)));
        assert_eq!(controller.queued_len(), 1);

        // Stale id dismissal is a no-op.
        controller.dismiss_id(id1 + 999);
        harness.tick();
        assert_eq!(harness.active_toast(), Some(("Saved".into(), None)));

        // Completing the first toast advances to the second.
        assert!(harness.dismiss_toast());
        assert_eq!(*events.borrow(), vec!["dismiss-1"]);
        assert_eq!(
            harness.active_toast(),
            Some(("Deleted".into(), Some("Undo".into())))
        );

        // Pressing action dismisses the second and immediately displays the follow-up.
        assert!(harness.press_toast_action());
        assert_eq!(*events.borrow(), vec!["dismiss-1", "dismiss-2", "undo"]);
        assert_eq!(harness.active_toast(), Some(("Restored".into(), None)));

        // Replacing fires on_dismiss for the replaced toast.
        controller.replace(Toast::new("Updated"));
        harness.tick();
        assert_eq!(harness.active_toast(), Some(("Updated".into(), None)));

        // Clearing removes active and queued toasts.
        controller.show(Toast::new("Queued"));
        assert_eq!(controller.queued_len(), 1);
        controller.clear();
        harness.tick();
        assert_eq!(harness.active_toast(), None);
        assert_eq!(controller.queued_len(), 0);
    }

    #[test]
    fn button_icon_and_tooltip_reactive_updates_without_tooltip_relayout() {
        use crate::widgets::CommonModifiers;

        const COPY_ICON: VectorAsset = VectorAsset {
            name: "kale_icons_copy",
            width: 24.0,
            height: 24.0,
            light_bytes: None,
            dark_bytes: None,
            light_pdf_bytes: None,
            dark_pdf_bytes: None,
        };
        const LOCK_ICON: VectorAsset = VectorAsset {
            name: "kale_icons_lock",
            width: 24.0,
            height: 24.0,
            light_bytes: None,
            dark_bytes: None,
            light_pdf_bytes: None,
            dark_pdf_bytes: None,
        };
        const SETTINGS_ICON: VectorAsset = VectorAsset {
            name: "kale_icons_settings",
            width: 24.0,
            height: 24.0,
            light_bytes: None,
            dark_bytes: None,
            light_pdf_bytes: None,
            dark_pdf_bytes: None,
        };

        let icon_sig: Rc<RefCell<Option<StoredSignal<VectorAsset>>>> = Rc::new(RefCell::new(None));
        let title_sig: Rc<RefCell<Option<StoredSignal<String>>>> = Rc::new(RefCell::new(None));
        let tip_sig: Rc<RefCell<Option<StoredSignal<String>>>> = Rc::new(RefCell::new(None));
        let lock_taps = Rc::new(Cell::new(0usize));
        let copy_taps = Rc::new(Cell::new(0usize));

        let harness = TestHarness::new({
            let icon_sig = icon_sig.clone();
            let title_sig = title_sig.clone();
            let tip_sig = tip_sig.clone();
            let lock_taps = lock_taps.clone();
            let copy_taps = copy_taps.clone();
            move |ctx| {
                let current_icon = ctx.create_signal(COPY_ICON);
                let current_title = ctx.create_signal("Copy".to_string());
                let current_tip = ctx.create_signal("Copy entry".to_string());
                *icon_sig.borrow_mut() = Some(current_icon.clone());
                *title_sig.borrow_mut() = Some(current_title.clone());
                *tip_sig.borrow_mut() = Some(current_tip.clone());

                ctx.child(
                    MockFlex::new(FlexProps::default().into_signal())
                        .with_child({
                            let copy_taps = copy_taps.clone();
                            move |_| {
                                MockButton::new(current_title, move || {
                                    copy_taps.set(copy_taps.get() + 1);
                                })
                                .icon(current_icon)
                                .role(ButtonRole::Primary)
                                .modifier(Modifier::new().tooltip(current_tip))
                            }
                        })
                        .with_child({
                            let lock_taps = lock_taps.clone();
                            move |_| {
                                MockButton::new("", move || {
                                    lock_taps.set(lock_taps.get() + 1);
                                })
                                .icon(LOCK_ICON)
                                .modifier(
                                    Modifier::new()
                                        .accessibility(Accessibility::new().label("Lock vault"))
                                        .tooltip("Lock vault"),
                                )
                            }
                        })
                        .with_child(|_| {
                            MockButton::new("", || {})
                                .icon(SETTINGS_ICON)
                                .enabled(false)
                                .modifier(
                                    Modifier::new()
                                        .accessibility(Accessibility::new().label("Settings"))
                                        .tooltip("Open settings"),
                                )
                        }),
                );
            }
        });

        let buttons: Vec<MockView> = {
            let mut out = Vec::new();
            harness.root().visit_visible(&mut |v| {
                if v.borrow().kind == MockKind::Button {
                    out.push(v.clone());
                }
            });
            out
        };
        assert_eq!(buttons.len(), 3);

        let copy_btn = &buttons[0];
        let lock_btn = &buttons[1];
        let settings_btn = &buttons[2];

        // Initial icon + label button state
        assert_eq!(copy_btn.borrow().text, "Copy");
        assert_eq!(copy_btn.borrow().vector_asset, Some(COPY_ICON));
        assert_eq!(copy_btn.borrow().tooltip.as_deref(), Some("Copy entry"));
        assert_eq!(copy_btn.borrow().button_role, ButtonRole::Primary);

        // Initial icon-only button state + tapping via accessibility label
        assert_eq!(lock_btn.borrow().text, "");
        assert_eq!(lock_btn.borrow().vector_asset, Some(LOCK_ICON));
        assert_eq!(lock_btn.borrow().tooltip.as_deref(), Some("Lock vault"));
        assert!(harness.tap_button("Lock vault"));
        assert_eq!(lock_taps.get(), 1);

        // Disabled icon-only button cannot be tapped
        assert!(!settings_btn.borrow().enabled);
        assert_eq!(settings_btn.borrow().vector_asset, Some(SETTINGS_ICON));
        assert!(!harness.tap_button("Settings"));

        // Updating tooltip text MUST NOT trigger layout invalidation
        let invalidations_before = copy_btn.borrow().layout_invalidations;
        tip_sig
            .borrow()
            .as_ref()
            .unwrap()
            .update("Copied! Click to copy again".to_string());
        harness.tick();
        assert_eq!(
            copy_btn.borrow().tooltip.as_deref(),
            Some("Copied! Click to copy again")
        );
        assert_eq!(copy_btn.borrow().layout_invalidations, invalidations_before);

        // Clearing tooltip via empty string sets None and still does not trigger relayout
        tip_sig.borrow().as_ref().unwrap().update(String::new());
        harness.tick();
        assert_eq!(copy_btn.borrow().tooltip, None);
        assert_eq!(copy_btn.borrow().layout_invalidations, invalidations_before);

        // Switching icon DOES trigger layout invalidation
        icon_sig.borrow().as_ref().unwrap().update(SETTINGS_ICON);
        harness.tick();
        assert_eq!(copy_btn.borrow().vector_asset, Some(SETTINGS_ICON));
        assert_eq!(
            copy_btn.borrow().layout_invalidations,
            invalidations_before + 1
        );

        // Switching title to empty (icon-only transition) DOES trigger layout invalidation
        title_sig.borrow().as_ref().unwrap().update(String::new());
        harness.tick();
        assert_eq!(copy_btn.borrow().text, "");
        assert_eq!(
            copy_btn.borrow().layout_invalidations,
            invalidations_before + 2
        );
    }

    #[test]
    fn menu_bar_reactive_items_checkbox_radio_and_dynamic_sections() {
        use crate::widgets::{
            DesktopPlatform, Key, KeyShortcut, MenuActionRole, MenuBar, MenuRole, StandardMenuItem,
            Window,
        };
        use kale_core::{IntoSignal, Signal};
        use std::cell::{Cell, RefCell};

        fn assert_desktop<P: DesktopPlatform>() {}
        assert_desktop::<MockPlatform>();

        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        enum Mode {
            System,
            Light,
            Dark,
        }

        let saves = Rc::new(Cell::new(0));
        let opened_recent = Rc::new(RefCell::new(String::new()));
        let dirty_slot: Rc<RefCell<Option<StoredSignal<bool>>>> = Rc::new(RefCell::new(None));
        let wrap_slot: Rc<RefCell<Option<StoredSignal<bool>>>> = Rc::new(RefCell::new(None));
        let mode_slot: Rc<RefCell<Option<StoredSignal<Mode>>>> = Rc::new(RefCell::new(None));
        let recent_slot: Rc<RefCell<Option<StoredSignal<Rc<[String]>>>>> =
            Rc::new(RefCell::new(None));
        let dev_slot: Rc<RefCell<Option<StoredSignal<bool>>>> = Rc::new(RefCell::new(None));

        let harness = TestHarness::new({
            let saves = saves.clone();
            let opened_recent = opened_recent.clone();
            let dirty_slot = dirty_slot.clone();
            let wrap_slot = wrap_slot.clone();
            let mode_slot = mode_slot.clone();
            let recent_slot = recent_slot.clone();
            let dev_slot = dev_slot.clone();
            move |ctx| {
                let dirty = ctx.create_signal(false);
                let wrap = ctx.create_signal(true);
                let mode = ctx.create_signal(Mode::System);
                let recent = ctx.create_signal(Rc::<[String]>::from(["a.md".to_string()]));
                let dev = ctx.create_signal(false);
                *dirty_slot.borrow_mut() = Some(dirty.clone());
                *wrap_slot.borrow_mut() = Some(wrap.clone());
                *mode_slot.borrow_mut() = Some(mode.clone());
                *recent_slot.borrow_mut() = Some(recent.clone());
                *dev_slot.borrow_mut() = Some(dev.clone());

                ctx.child(MockWindow::new(
                    "Editor".to_string().into_signal(),
                    move |ctx: &mut SetupContext| {
                        ctx.child(MenuBar::<MockPlatform>::new(move |bar| {
                            bar.menu("File", move |m| {
                                let saves = saves.clone();
                                m.item("Save", move || saves.set(saves.get() + 1))
                                    .shortcut(KeyShortcut::primary(Key::char('s')))
                                    .enabled(dirty.clone());
                                m.submenu("Open Recent", move |sub| {
                                    let opened = opened_recent.clone();
                                    sub.dynamic(recent, move |files, dm| {
                                        for f in files.iter().cloned() {
                                            let opened = opened.clone();
                                            let label = f.clone();
                                            dm.item(f, move || {
                                                *opened.borrow_mut() = label.clone()
                                            });
                                        }
                                    });
                                });
                                m.separator();
                                m.standard(StandardMenuItem::Quit);
                            });

                            bar.menu("View", move |m| {
                                let wrap_cb = wrap.clone();
                                m.checkbox("Word Wrap", wrap.clone(), move |checked| {
                                    wrap_cb.update_if_changes(checked);
                                });
                                let mode_cb = mode.clone();
                                m.submenu("Theme", move |sub| {
                                    sub.radio_group(
                                        mode,
                                        [
                                            (Mode::System, "System"),
                                            (Mode::Light, "Light"),
                                            (Mode::Dark, "Dark"),
                                        ],
                                        move |next| mode_cb.update_if_changes(next),
                                    );
                                });
                                m.when(dev, |dm| {
                                    dm.separator();
                                    dm.item("Inspect", || {});
                                });
                            });

                            bar.menu("Help", |m| {
                                m.item("About", || {}).role(MenuActionRole::About);
                            })
                            .role(MenuRole::Help);
                        }));
                    },
                    800.0,
                    600.0,
                ));
            }
        });

        let bar = harness.menu_bar().expect("window menu bar mounted");
        assert_eq!(bar.len(), 3);
        assert_eq!(bar[0].title, "File");
        assert_eq!(bar[2].role, MenuRole::Help);

        let save = KeyShortcut::primary(Key::char('s'));
        assert!(!harness.press_shortcut(save));
        // Save starts disabled so triggering fails.
        assert!(!bar[0].entries[0].enabled);
        assert!(!harness.trigger_menu_bar_item(&["File", "Save"]));
        assert_eq!(saves.get(), 0);

        // Enabling Save reactively lets it trigger.
        dirty_slot.borrow().as_ref().unwrap().update(true);
        harness.tick();
        assert!(harness.trigger_menu_bar_item(&["File", "Save"]));
        assert_eq!(saves.get(), 1);
        assert!(harness.press_shortcut(save));
        assert_eq!(saves.get(), 2);

        // Checkbox toggles reactively.
        assert!(harness.trigger_menu_bar_item(&["View", "Word Wrap"]));
        assert!(!wrap_slot.borrow().as_ref().unwrap().read());

        // Radio group switches selection.
        assert!(harness.trigger_menu_bar_item(&["View", "Theme", "Dark"]));
        assert_eq!(mode_slot.borrow().as_ref().unwrap().read(), Mode::Dark);

        // Dynamic submenu updates in place.
        assert!(harness.trigger_menu_bar_item(&["File", "Open Recent", "a.md"]));
        assert_eq!(*opened_recent.borrow(), "a.md");
        recent_slot
            .borrow()
            .as_ref()
            .unwrap()
            .update(Rc::from(["b.md".to_string(), "c.md".to_string()]));
        harness.tick();
        assert!(!harness.trigger_menu_bar_item(&["File", "Open Recent", "a.md"]));
        assert!(harness.trigger_menu_bar_item(&["File", "Open Recent", "c.md"]));
        assert_eq!(*opened_recent.borrow(), "c.md");

        // Conditional `.when(...)` reveals and hides Inspect cleanly.
        assert!(!harness.trigger_menu_bar_item(&["View", "Inspect"]));
        dev_slot.borrow().as_ref().unwrap().update(true);
        harness.tick();
        assert!(harness.trigger_menu_bar_item(&["View", "Inspect"]));
        dev_slot.borrow().as_ref().unwrap().update(false);
        harness.tick();
        assert!(!harness.trigger_menu_bar_item(&["View", "Inspect"]));
    }

    #[test]
    fn menu_bar_supports_app_scope_window_override_and_lifo_restoration() {
        use crate::widgets::{Key, MenuBar, Window};
        use kale_core::{IntoSignal, Show, Signal};
        use std::cell::RefCell;

        let override_slot: Rc<RefCell<Option<StoredSignal<bool>>>> = Rc::new(RefCell::new(None));

        let harness = TestHarness::new({
            let override_slot = override_slot.clone();
            move |ctx| {
                let show_override = ctx.create_signal(false);
                *override_slot.borrow_mut() = Some(show_override.clone());

                // App-level default menu bar.
                ctx.child(MenuBar::<MockPlatform>::new(|bar| {
                    bar.menu("AppFile", |m| {
                        m.item("AppAction", || {});
                    });
                }));

                // Secondary window without its own menu bar inherits app menu.
                ctx.child(MockWindow::new(
                    "Settings".to_string().into_signal(),
                    |_: &mut SetupContext| {},
                    400.0,
                    300.0,
                ));

                // Main window with a base menu bar and a Show-mounted LIFO override.
                ctx.child(MockWindow::new(
                    "Main".to_string().into_signal(),
                    move |ctx: &mut SetupContext| {
                        ctx.child(MenuBar::<MockPlatform>::new(|bar| {
                            bar.menu("MainFile", |m| {
                                m.item("MainAction", || {})
                                    .shortcut(KeyShortcut::plain(Key::F(2)));
                            });
                        }));
                        ctx.child(Show::new(
                            move || show_override.read(),
                            || {
                                Box::new(MenuBar::<MockPlatform>::new(|bar| {
                                    bar.menu("ModalFile", |m| {
                                        m.item("ModalAction", || {});
                                    });
                                }))
                            },
                            || Box::new(()),
                        ));
                    },
                    800.0,
                    600.0,
                ));
            }
        });

        assert_eq!(harness.app_menu_bar().unwrap()[0].title, "AppFile");
        assert_eq!(
            harness.window_menu_bar("Settings").unwrap()[0].title,
            "AppFile"
        );
        assert_eq!(
            harness.window_menu_bar("Main").unwrap()[0].title,
            "MainFile"
        );

        let shortcut = KeyShortcut::plain(Key::F(2));
        assert!(harness.press_shortcut(shortcut));

        // Showing nested MenuBar pushes onto Main's LIFO stack.
        override_slot.borrow().as_ref().unwrap().update(true);
        harness.tick();
        assert_eq!(
            harness.window_menu_bar("Main").unwrap()[0].title,
            "ModalFile"
        );

        assert!(!harness.press_shortcut(shortcut));

        // Hiding nested MenuBar pops and restores MainFile.
        override_slot.borrow().as_ref().unwrap().update(false);
        harness.tick();
        assert!(harness.press_shortcut(shortcut));
        assert_eq!(
            harness.window_menu_bar("Main").unwrap()[0].title,
            "MainFile"
        );
    }

    #[test]
    fn tray_dynamic_submenu_filters_window_items_and_invokes_quit() {
        let harness = TestHarness::new(|ctx| {
            ctx.child(
                SystemTray::<MockPlatform>::new(TrayIcon::None).menu(|menu| {
                    menu.submenu("More", |sub| {
                        sub.when(true, |items| {
                            items.standard(StandardMenuItem::Cut);
                            items.separator();
                            items.standard(StandardMenuItem::Quit).title("Exit");
                        });
                    });
                }),
            );
        });
        let trays = harness.tray_icons();
        let MockMenuEntryKind::Submenu(items) = &trays[0].menu.as_ref().unwrap()[0].kind else {
            panic!("expected submenu");
        };
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].title, "Exit");
        assert!(harness.trigger_tray_menu_item(0, &["More", "Exit"]));
        assert!(harness.quit_requested());
    }

    #[test]
    fn system_tray_reactive_props_events_menu_and_disposal() {
        use crate::widgets::{
            DockVisibility, StandardMenuItem, SystemTray, TrayEvent, TrayIcon,
            TrayScrollOrientation,
        };
        use kale_core::{Show, Signal};
        use std::cell::{Cell, RefCell};

        let icon_a = VectorAsset {
            name: "tray_locked",
            width: 18.0,
            height: 18.0,
            light_bytes: Some(b"<svg/>"),
            dark_bytes: None,
            light_pdf_bytes: None,
            dark_pdf_bytes: None,
        };
        let icon_b = VectorAsset {
            name: "tray_unlocked",
            width: 18.0,
            height: 18.0,
            light_bytes: Some(b"<svg/>"),
            dark_bytes: None,
            light_pdf_bytes: None,
            dark_pdf_bytes: None,
        };

        let show_tray_slot: Rc<RefCell<Option<StoredSignal<bool>>>> = Rc::new(RefCell::new(None));
        let locked_slot: Rc<RefCell<Option<StoredSignal<bool>>>> = Rc::new(RefCell::new(None));
        let visible_slot: Rc<RefCell<Option<StoredSignal<bool>>>> = Rc::new(RefCell::new(None));
        let dock_slot: Rc<RefCell<Option<StoredSignal<DockVisibility>>>> =
            Rc::new(RefCell::new(None));
        let events: Rc<RefCell<Vec<TrayEvent>>> = Rc::new(RefCell::new(Vec::new()));
        let opens = Rc::new(Cell::new(0usize));

        let harness = TestHarness::new({
            let show_tray_slot = show_tray_slot.clone();
            let locked_slot = locked_slot.clone();
            let visible_slot = visible_slot.clone();
            let dock_slot = dock_slot.clone();
            let events = events.clone();
            let opens = opens.clone();
            move |ctx| {
                let show_tray = ctx.create_signal(true);
                let locked = ctx.create_signal(true);
                let visible = ctx.create_signal(true);
                let dock = ctx.create_signal(DockVisibility::WhenWindowOpen);
                *show_tray_slot.borrow_mut() = Some(show_tray.clone());
                *locked_slot.borrow_mut() = Some(locked.clone());
                *visible_slot.borrow_mut() = Some(visible.clone());
                *dock_slot.borrow_mut() = Some(dock.clone());

                ctx.child(Show::new(
                    move || show_tray.read(),
                    move || {
                        let locked_icon = locked.clone();
                        let locked_tip = locked.clone();
                        let locked_title = locked.clone();
                        let locked_menu = locked.clone();
                        let locked_when = locked.clone();
                        let visible = visible.clone();
                        let dock = dock.clone();
                        let events = events.clone();
                        let opens = opens.clone();
                        Box::new(
                            SystemTray::<MockPlatform>::new(move || {
                                if locked_icon.read() {
                                    TrayIcon::template(icon_a)
                                } else {
                                    TrayIcon::vector(icon_b)
                                }
                            })
                            .id("kale.test.tray")
                            .title(move || {
                                if locked_title.read() {
                                    "Locked"
                                } else {
                                    "Open"
                                }
                                .into()
                            })
                            .tooltip(move || {
                                if locked_tip.read() {
                                    "Vault locked".into()
                                } else {
                                    "Vault unlocked".into()
                                }
                            })
                            .visible(visible)
                            .dock_visibility(dock)
                            .on_click(move || opens.set(opens.get() + 1))
                            .on_event(move |ev| events.borrow_mut().push(ev))
                            .menu(move |m| {
                                let l = locked_menu.clone();
                                m.checkbox("Locked", locked_menu.clone(), move |v| {
                                    l.update_if_changes(v);
                                });
                                m.when(
                                    move || !locked_when.read(),
                                    |sub| {
                                        sub.item("Copy Password", || {});
                                    },
                                );
                                m.separator();
                                m.standard(StandardMenuItem::Cut); // filtered out
                                m.standard(StandardMenuItem::Quit);
                            }),
                        )
                    },
                    || Box::new(()),
                ));
            }
        });

        let trays = harness.tray_icons();
        assert_eq!(trays.len(), 1);
        assert_eq!(trays[0].id.as_deref(), Some("kale.test.tray"));
        assert_eq!(trays[0].icon, TrayIcon::template(icon_a));
        assert_eq!(trays[0].title.as_deref(), Some("Locked"));
        assert_eq!(trays[0].tooltip.as_deref(), Some("Vault locked"));
        assert!(trays[0].visible);
        assert!(trays[0].keep_alive);
        assert_eq!(trays[0].dock_visibility, DockVisibility::WhenWindowOpen);
        assert!(!trays[0].menu_on_left_click);

        // Window-bound StandardMenuItem::Cut was stripped; Locked, Separator, Quit remain.
        let menu = trays[0].menu.as_ref().unwrap();
        assert_eq!(menu.len(), 3);
        assert_eq!(menu[0].title, "Locked");
        assert!(matches!(menu[1].kind, MockMenuEntryKind::Separator));
        assert!(matches!(
            menu[2].kind,
            MockMenuEntryKind::Standard(StandardMenuItem::Quit)
        ));

        // Events dispatch cleanly.
        assert!(harness.trigger_tray_event(0, TrayEvent::Click));
        assert!(harness.trigger_tray_event(0, TrayEvent::DoubleClick));
        assert!(harness.trigger_tray_event(0, TrayEvent::MiddleClick));
        assert!(harness.trigger_tray_event(
            0,
            TrayEvent::Scroll {
                delta: 1,
                orientation: TrayScrollOrientation::Vertical,
            }
        ));
        assert_eq!(opens.get(), 1);
        assert_eq!(events.borrow().len(), 4);

        // Toggling Locked checkbox updates icon, title, tooltip, and `.when(...)` item.
        assert!(harness.trigger_tray_menu_item(0, &["Locked"]));
        let trays = harness.tray_icons();
        assert_eq!(trays[0].icon, TrayIcon::vector(icon_b));
        assert_eq!(trays[0].title.as_deref(), Some("Open"));
        assert_eq!(trays[0].tooltip.as_deref(), Some("Vault unlocked"));
        let menu = trays[0].menu.as_ref().unwrap();
        assert_eq!(menu.len(), 4); // Locked, Copy Password, Separator, Quit
        assert_eq!(menu[1].title, "Copy Password");

        // StandardMenuItem::Quit triggers MockPlatform::quit_app().
        assert!(!harness.quit_requested());
        assert!(harness.trigger_tray_menu_item(0, &["Quit"]));
        assert!(harness.quit_requested());

        // Hiding tray suppresses events while keeping it mounted.
        visible_slot.borrow().as_ref().unwrap().update(false);
        harness.tick();
        assert!(!harness.tray_icons()[0].visible);
        assert!(!harness.trigger_tray_event(0, TrayEvent::Click));
        assert!(!harness.trigger_tray_menu_item(0, &["Locked"]));

        // Reactive dock visibility update.
        dock_slot
            .borrow()
            .as_ref()
            .unwrap()
            .update(DockVisibility::Never);
        harness.tick();
        assert_eq!(
            harness.tray_icons()[0].dock_visibility,
            DockVisibility::Never
        );

        // Unmounting via Show disposes the tray cleanly.
        show_tray_slot.borrow().as_ref().unwrap().update(false);
        harness.tick();
        assert!(harness.tray_icons().is_empty());
    }
}
