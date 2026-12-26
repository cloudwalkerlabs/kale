use crate::widgets::{
    DesktopPlatform, Key, KeyShortcut, Menu, MenuBar, MenuBarPlatform, MenuEntry, MenuRole,
    StandardMenuItem, normalize_entries, resolve_macos_menu_bar,
};
use kale_core::{ComponentId, SetupContext, Signal};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSApplication, NSControlStateValueOff, NSControlStateValueOn, NSEventModifierFlags, NSMenu,
    NSMenuItem, NSMenuItemValidation,
};
use objc2_foundation::{MainThreadMarker, NSObject, NSObjectProtocol, NSProcessInfo, NSString};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_MENU_BAR_ID: AtomicU64 = AtomicU64::new(1);

struct MenuTargetState {
    on_action: Rc<dyn Fn()>,
    enabled: Rc<Cell<bool>>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "KaleMenuTarget"]
    #[ivars = MenuTargetState]
    struct KaleMenuTarget;

    unsafe impl NSObjectProtocol for KaleMenuTarget {}

    unsafe impl NSMenuItemValidation for KaleMenuTarget {
        #[unsafe(method(validateMenuItem:))]
        fn validate_menu_item(&self, _: &NSMenuItem) -> bool {
            self.ivars().enabled.get()
        }
    }

    impl KaleMenuTarget {
        #[unsafe(method(menuAction:))]
        fn menu_action(&self, _: Option<&AnyObject>) {
            if self.ivars().enabled.get() {
                (self.ivars().on_action)();
            }
        }
    }
);

impl KaleMenuTarget {
    fn new(
        mtm: MainThreadMarker,
        enabled: Rc<Cell<bool>>,
        on_action: Rc<dyn Fn()>,
    ) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(MenuTargetState { on_action, enabled });
        unsafe { msg_send![super(this), init] }
    }
}

/// Retains Objective-C targets and child slot handles alive for the lifetime
/// of a mounted menu bar or dynamic section.
struct RetainedHandles {
    _targets: Vec<Retained<KaleMenuTarget>>,
    _submenus: Vec<Retained<NSMenu>>,
    _nested: Vec<Rc<RefCell<RetainedHandles>>>,
}

impl RetainedHandles {
    fn new() -> Self {
        Self {
            _targets: Vec::new(),
            _submenus: Vec::new(),
            _nested: Vec::new(),
        }
    }
}

#[derive(Clone)]
struct InstalledAppKitMenu {
    main_menu: Retained<NSMenu>,
    windows_menu: Option<Retained<NSMenu>>,
    help_menu: Option<Retained<NSMenu>>,
    services_menu: Option<Retained<NSMenu>>,
    _handles: Rc<RefCell<RetainedHandles>>,
}

#[derive(Default)]
struct MenuCoordinator {
    app_stack: Vec<(u64, InstalledAppKitMenu)>,
    window_stacks: HashMap<usize, Vec<(u64, InstalledAppKitMenu)>>,
    active_window: Option<usize>,
    installed_id: Option<u64>,
}

thread_local! {
    static COORDINATOR: RefCell<MenuCoordinator> = RefCell::new(MenuCoordinator::default());
}

fn install_menu(mtm: MainThreadMarker, id: u64, menu: &InstalledAppKitMenu) {
    let app = NSApplication::sharedApplication(mtm);
    app.setMainMenu(Some(&menu.main_menu));
    app.setWindowsMenu(menu.windows_menu.as_deref());
    app.setHelpMenu(menu.help_menu.as_deref());
    app.setServicesMenu(menu.services_menu.as_deref());
    COORDINATOR.with(|coord| {
        coord.borrow_mut().installed_id = Some(id);
    });
}

fn sync_active_menu(mtm: MainThreadMarker, allow_keep_existing: bool) {
    let chosen = COORDINATOR.with(|coord| {
        let coord = coord.borrow();
        let window_choice = coord
            .active_window
            .and_then(|win| coord.window_stacks.get(&win))
            .and_then(|stack| stack.last())
            .cloned();
        if window_choice.is_some() {
            return window_choice;
        }
        if let Some(app_choice) = coord.app_stack.last().cloned() {
            return Some(app_choice);
        }
        if allow_keep_existing && coord.installed_id.is_some() {
            // Keep the previously active window's menu bar visible when a
            // menu-less secondary window (e.g. Settings) becomes key.
            return None;
        }
        // Fallback to any remaining window menu bar if the previously active
        // one was disposed.
        coord
            .window_stacks
            .values()
            .find_map(|stack| stack.last().cloned())
    });

    if let Some((id, menu)) = chosen {
        let already = COORDINATOR.with(|coord| coord.borrow().installed_id == Some(id));
        if !already {
            install_menu(mtm, id, &menu);
        }
    } else if !allow_keep_existing {
        let app = NSApplication::sharedApplication(mtm);
        app.setMainMenu(None);
        app.setWindowsMenu(None);
        app.setHelpMenu(None);
        app.setServicesMenu(None);
        COORDINATOR.with(|coord| {
            coord.borrow_mut().installed_id = None;
        });
    }
}

pub(super) fn on_window_became_key(window_ptr: usize) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    COORDINATOR.with(|coord| {
        coord.borrow_mut().active_window = Some(window_ptr);
    });
    sync_active_menu(mtm, true);
}

pub(super) fn on_window_closed(window_ptr: usize) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let cleared_active = COORDINATOR.with(|coord| {
        let mut coord = coord.borrow_mut();
        coord.window_stacks.remove(&window_ptr);
        if coord.active_window == Some(window_ptr) {
            coord.active_window = None;
            true
        } else {
            false
        }
    });
    if cleared_active {
        sync_active_menu(mtm, false);
    }
}

fn app_display_name() -> String {
    let name = NSProcessInfo::processInfo().processName().to_string();
    if name.is_empty() {
        "Application".into()
    } else {
        name
    }
}

fn key_equivalent_for_shortcut(shortcut: KeyShortcut) -> (String, NSEventModifierFlags) {
    let key = match shortcut.key {
        Key::Char(ch) => ch.to_ascii_lowercase().to_string(),
        Key::Escape => "\u{001b}".into(),
        Key::Enter => "\r".into(),
        Key::Backspace => "\u{0008}".into(),
        Key::Delete => "\u{007f}".into(),
        Key::Tab => "\t".into(),
        Key::Up => "\u{f700}".into(),
        Key::Down => "\u{f701}".into(),
        Key::Left => "\u{f702}".into(),
        Key::Right => "\u{f703}".into(),
        Key::Home => "\u{f729}".into(),
        Key::End => "\u{f72b}".into(),
        Key::PageUp => "\u{f72c}".into(),
        Key::PageDown => "\u{f72d}".into(),
        Key::F(n) if (1..=12).contains(&n) => char::from_u32(0xF704 + u32::from(n - 1))
            .map(|c| c.to_string())
            .unwrap_or_default(),
        Key::F(_) => String::new(),
    };
    let mut mask = NSEventModifierFlags::empty();
    if shortcut.modifiers.primary {
        mask |= NSEventModifierFlags::Command;
    }
    if shortcut.modifiers.shift {
        mask |= NSEventModifierFlags::Shift;
    }
    if shortcut.modifiers.alt {
        mask |= NSEventModifierFlags::Option;
    }
    (key, mask)
}

fn apply_shortcut(item: &NSMenuItem, shortcut: Option<KeyShortcut>) {
    if let Some(shortcut) = shortcut {
        let (key, mask) = key_equivalent_for_shortcut(shortcut);
        item.setKeyEquivalent(&NSString::from_str(&key));
        item.setKeyEquivalentModifierMask(mask);
    }
}

enum MenuSlot {
    Static(usize),
    Dynamic {
        items: Vec<Retained<NSMenuItem>>,
        _handles: Rc<RefCell<RetainedHandles>>,
    },
}

impl MenuSlot {
    fn len(&self) -> usize {
        match self {
            Self::Static(n) => *n,
            Self::Dynamic { items, .. } => items.len(),
        }
    }
}

/// Hides leading, trailing, and consecutive separators after a dynamic splice
/// so empty dynamic sections never leave stray divider lines.
fn normalize_separator_visibility(menu: &NSMenu) {
    let count = menu.numberOfItems();
    let mut saw_visible_non_sep = false;
    let mut last_visible_sep: Option<Retained<NSMenuItem>> = None;

    for i in 0..count {
        let Some(item) = menu.itemAtIndex(i) else {
            continue;
        };
        if item.isSeparatorItem() {
            if !saw_visible_non_sep || last_visible_sep.is_some() {
                item.setHidden(true);
            } else {
                item.setHidden(false);
                last_visible_sep = Some(item);
            }
        } else if !item.isHidden() {
            saw_visible_non_sep = true;
            last_visible_sep = None;
        }
    }

    if let Some(trailing) = last_visible_sep {
        trailing.setHidden(true);
    }
}

fn build_standard_item(
    ctx: &SetupContext,
    mtm: MainThreadMarker,
    kind: StandardMenuItem,
    title_override: Option<Rc<dyn Signal<Value = String>>>,
    app_name: &str,
    services_slot: &mut Option<Retained<NSMenu>>,
    handles: &mut RetainedHandles,
) -> Retained<NSMenuItem> {
    let default_title = kind.default_title(Some(app_name));
    let (action, key_eq, modifiers): (Option<objc2::runtime::Sel>, &str, NSEventModifierFlags) =
        match kind {
            StandardMenuItem::Undo => (Some(sel!(undo:)), "z", NSEventModifierFlags::Command),
            StandardMenuItem::Redo => (
                Some(sel!(redo:)),
                "z",
                NSEventModifierFlags::Command | NSEventModifierFlags::Shift,
            ),
            StandardMenuItem::Cut => (Some(sel!(cut:)), "x", NSEventModifierFlags::Command),
            StandardMenuItem::Copy => (Some(sel!(copy:)), "c", NSEventModifierFlags::Command),
            StandardMenuItem::Paste => (Some(sel!(paste:)), "v", NSEventModifierFlags::Command),
            StandardMenuItem::SelectAll => {
                (Some(sel!(selectAll:)), "a", NSEventModifierFlags::Command)
            }
            StandardMenuItem::CloseWindow => (
                Some(sel!(performClose:)),
                "w",
                NSEventModifierFlags::Command,
            ),
            StandardMenuItem::Minimize => (
                Some(sel!(performMiniaturize:)),
                "m",
                NSEventModifierFlags::Command,
            ),
            StandardMenuItem::Zoom => (Some(sel!(performZoom:)), "", NSEventModifierFlags::empty()),
            StandardMenuItem::ToggleFullscreen => (
                Some(sel!(toggleFullScreen:)),
                "f",
                NSEventModifierFlags::Control | NSEventModifierFlags::Command,
            ),
            StandardMenuItem::About => (
                Some(sel!(orderFrontStandardAboutPanel:)),
                "",
                NSEventModifierFlags::empty(),
            ),
            StandardMenuItem::Preferences => (None, ",", NSEventModifierFlags::Command),
            StandardMenuItem::Quit => (Some(sel!(terminate:)), "q", NSEventModifierFlags::Command),
            StandardMenuItem::Hide => (Some(sel!(hide:)), "h", NSEventModifierFlags::Command),
            StandardMenuItem::HideOthers => (
                Some(sel!(hideOtherApplications:)),
                "h",
                NSEventModifierFlags::Option | NSEventModifierFlags::Command,
            ),
            StandardMenuItem::ShowAll => (
                Some(sel!(unhideAllApplications:)),
                "",
                NSEventModifierFlags::empty(),
            ),
            StandardMenuItem::Services => (None, "", NSEventModifierFlags::empty()),
        };

    let item = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            mtm.alloc(),
            &NSString::from_str(&default_title),
            action,
            &NSString::from_str(key_eq),
        )
    };
    if !key_eq.is_empty() {
        item.setKeyEquivalentModifierMask(modifiers);
    }

    if kind == StandardMenuItem::Services {
        let services_menu = NSMenu::initWithTitle(mtm.alloc(), &NSString::from_str("Services"));
        item.setSubmenu(Some(&services_menu));
        *services_slot = Some(services_menu.clone());
        handles._submenus.push(services_menu);
    }

    if let Some(title_sig) = title_override {
        let item_for_title = item.clone();
        ctx.create_effect(move |_, _| {
            item_for_title.setTitle(&NSString::from_str(&title_sig.read()));
        });
    }

    item
}

fn build_entries_into_vec(
    ctx: &SetupContext,
    mtm: MainThreadMarker,
    entries: Vec<MenuEntry>,
    app_name: &str,
    services_slot: &mut Option<Retained<NSMenu>>,
    handles: &mut RetainedHandles,
    parent_menu_for_dynamic: Option<(&Retained<NSMenu>, &Rc<RefCell<Vec<MenuSlot>>>)>,
) -> Vec<Retained<NSMenuItem>> {
    let mut out = Vec::new();
    for entry in entries {
        match entry {
            MenuEntry::Action(action) => {
                let enabled_cell = Rc::new(Cell::new(true));
                let target = KaleMenuTarget::new(mtm, enabled_cell.clone(), {
                    let action = action.clone();
                    Rc::new(move || action.invoke())
                });
                let item = unsafe {
                    NSMenuItem::initWithTitle_action_keyEquivalent(
                        mtm.alloc(),
                        &NSString::from_str(""),
                        Some(sel!(menuAction:)),
                        &NSString::from_str(""),
                    )
                };
                unsafe { item.setTarget(Some(&target)) };
                apply_shortcut(&item, action.shortcut);

                let item_for_title = item.clone();
                let title_sig = action.title.clone();
                ctx.create_effect(move |_, _| {
                    item_for_title.setTitle(&NSString::from_str(&title_sig.read()));
                });

                let item_for_enabled = item.clone();
                let enabled_sig = action.enabled.clone();
                ctx.create_effect(move |_, _| {
                    let enabled = enabled_sig.read();
                    enabled_cell.set(enabled);
                    item_for_enabled.setEnabled(enabled);
                });

                handles._targets.push(target);
                out.push(item);
                if let Some((_, slots)) = parent_menu_for_dynamic {
                    slots.borrow_mut().push(MenuSlot::Static(1));
                }
            }
            MenuEntry::Toggle(toggle) => {
                let enabled_cell = Rc::new(Cell::new(true));
                let target = KaleMenuTarget::new(mtm, enabled_cell.clone(), {
                    let toggle = toggle.clone();
                    Rc::new(move || toggle.toggle())
                });
                let item = unsafe {
                    NSMenuItem::initWithTitle_action_keyEquivalent(
                        mtm.alloc(),
                        &NSString::from_str(""),
                        Some(sel!(menuAction:)),
                        &NSString::from_str(""),
                    )
                };
                unsafe { item.setTarget(Some(&target)) };
                apply_shortcut(&item, toggle.shortcut);

                let item_for_title = item.clone();
                let title_sig = toggle.title.clone();
                ctx.create_effect(move |_, _| {
                    item_for_title.setTitle(&NSString::from_str(&title_sig.read()));
                });

                let item_for_checked = item.clone();
                let checked_sig = toggle.checked.clone();
                ctx.create_effect(move |_, _| {
                    item_for_checked.setState(if checked_sig.read() {
                        NSControlStateValueOn
                    } else {
                        NSControlStateValueOff
                    });
                });

                let item_for_enabled = item.clone();
                let enabled_sig = toggle.enabled.clone();
                ctx.create_effect(move |_, _| {
                    let enabled = enabled_sig.read();
                    enabled_cell.set(enabled);
                    item_for_enabled.setEnabled(enabled);
                });

                handles._targets.push(target);
                out.push(item);
                if let Some((_, slots)) = parent_menu_for_dynamic {
                    slots.borrow_mut().push(MenuSlot::Static(1));
                }
            }
            MenuEntry::RadioGroup(group) => {
                let group = Rc::new(group);
                let count = group.options.len();
                for (index, option) in group.options.iter().enumerate() {
                    let enabled_cell = Rc::new(Cell::new(true));
                    let group_cb = group.clone();
                    let target = KaleMenuTarget::new(
                        mtm,
                        enabled_cell.clone(),
                        Rc::new(move || group_cb.select(index)),
                    );
                    let item = unsafe {
                        NSMenuItem::initWithTitle_action_keyEquivalent(
                            mtm.alloc(),
                            &NSString::from_str(""),
                            Some(sel!(menuAction:)),
                            &NSString::from_str(""),
                        )
                    };
                    unsafe { item.setTarget(Some(&target)) };

                    let item_for_title = item.clone();
                    let title_sig = option.title.clone();
                    ctx.create_effect(move |_, _| {
                        item_for_title.setTitle(&NSString::from_str(&title_sig.read()));
                    });

                    let item_for_checked = item.clone();
                    let selected_sig = group.selected.clone();
                    ctx.create_effect(move |_, _| {
                        item_for_checked.setState(if selected_sig.read() == Some(index) {
                            NSControlStateValueOn
                        } else {
                            NSControlStateValueOff
                        });
                    });

                    let item_for_enabled = item.clone();
                    let enabled_sig = group.enabled.clone();
                    ctx.create_effect(move |_, _| {
                        let enabled = enabled_sig.read();
                        enabled_cell.set(enabled);
                        item_for_enabled.setEnabled(enabled);
                    });

                    handles._targets.push(target);
                    out.push(item);
                }
                if let Some((_, slots)) = parent_menu_for_dynamic {
                    slots.borrow_mut().push(MenuSlot::Static(count));
                }
            }
            MenuEntry::Submenu(submenu) => {
                let (ns_submenu, sub_handles) =
                    build_ns_menu(ctx, mtm, submenu.clone(), app_name, services_slot);
                let item = unsafe {
                    NSMenuItem::initWithTitle_action_keyEquivalent(
                        mtm.alloc(),
                        &NSString::from_str(""),
                        None,
                        &NSString::from_str(""),
                    )
                };
                item.setSubmenu(Some(&ns_submenu));

                let item_for_title = item.clone();
                let menu_for_title = ns_submenu.clone();
                let title_sig = submenu.title.clone();
                ctx.create_effect(move |_, _| {
                    let text = title_sig.read();
                    let ns = NSString::from_str(&text);
                    item_for_title.setTitle(&ns);
                    menu_for_title.setTitle(&ns);
                });

                let item_for_enabled = item.clone();
                let enabled_sig = submenu.enabled.clone();
                ctx.create_effect(move |_, _| {
                    item_for_enabled.setEnabled(enabled_sig.read());
                });

                handles._submenus.push(ns_submenu);
                handles._nested.push(sub_handles);
                out.push(item);
                if let Some((_, slots)) = parent_menu_for_dynamic {
                    slots.borrow_mut().push(MenuSlot::Static(1));
                }
            }
            MenuEntry::Separator => {
                out.push(NSMenuItem::separatorItem(mtm));
                if let Some((_, slots)) = parent_menu_for_dynamic {
                    slots.borrow_mut().push(MenuSlot::Static(1));
                }
            }
            MenuEntry::Standard(std_item) => {
                let item = build_standard_item(
                    ctx,
                    mtm,
                    std_item.kind,
                    std_item.title,
                    app_name,
                    services_slot,
                    handles,
                );
                out.push(item);
                if let Some((_, slots)) = parent_menu_for_dynamic {
                    slots.borrow_mut().push(MenuSlot::Static(1));
                }
            }
            MenuEntry::Dynamic(section) => {
                if let Some((parent_menu, slots)) = parent_menu_for_dynamic {
                    let slot_index = {
                        let mut slots_mut = slots.borrow_mut();
                        let idx = slots_mut.len();
                        slots_mut.push(MenuSlot::Dynamic {
                            items: Vec::new(),
                            _handles: Rc::new(RefCell::new(RetainedHandles::new())),
                        });
                        idx
                    };
                    let parent_comp = ctx.component_id();
                    let child_scope: Rc<RefCell<Option<ComponentId>>> = Rc::new(RefCell::new(None));
                    let parent_menu = parent_menu.clone();
                    let slots = slots.clone();
                    let app_name_owned = app_name.to_string();
                    let child_for_effect = child_scope.clone();
                    ctx.create_effect(move |scope, _| {
                        let next_entries = normalize_entries((section.build)(), false);
                        if let Some(prev) = child_for_effect.borrow_mut().take() {
                            scope.dispose_component(prev);
                        }
                        let start_offset: usize = {
                            let mut slots_mut = slots.borrow_mut();
                            let start = slots_mut[..slot_index].iter().map(MenuSlot::len).sum();
                            if let MenuSlot::Dynamic { items, _handles } =
                                &mut slots_mut[slot_index]
                            {
                                for old in items.drain(..) {
                                    parent_menu.removeItem(&old);
                                }
                                *_handles.borrow_mut() = RetainedHandles::new();
                            }
                            start
                        };

                        let new_handles = Rc::new(RefCell::new(RetainedHandles::new()));
                        let (comp_id, new_items) = scope.setup_child(parent_comp, |child_ctx| {
                            let mut dummy_services = None;
                            let mut h = new_handles.borrow_mut();
                            build_entries_into_vec(
                                child_ctx,
                                mtm,
                                next_entries,
                                &app_name_owned,
                                &mut dummy_services,
                                &mut h,
                                None,
                            )
                        });
                        *child_for_effect.borrow_mut() = Some(comp_id);
                        for (i, item) in new_items.iter().enumerate() {
                            parent_menu.insertItem_atIndex(item, (start_offset + i) as isize);
                        }
                        if let MenuSlot::Dynamic { items, _handles } =
                            &mut slots.borrow_mut()[slot_index]
                        {
                            *items = new_items;
                            *_handles = new_handles;
                        }
                        normalize_separator_visibility(&parent_menu);
                    });

                    let scope_for_cleanup = ctx.scope();
                    ctx.on_cleanup(move || {
                        if let Some(prev) = child_scope.borrow_mut().take() {
                            scope_for_cleanup.dispose_component(prev);
                        }
                    });
                } else {
                    // Nested dynamic inside a dynamic section: flatten directly
                    // into the rebuilding child scope.
                    let nested_entries = normalize_entries((section.build)(), false);
                    let mut nested = build_entries_into_vec(
                        ctx,
                        mtm,
                        nested_entries,
                        app_name,
                        services_slot,
                        handles,
                        None,
                    );
                    out.append(&mut nested);
                }
            }
        }
    }
    out
}

fn build_ns_menu(
    ctx: &SetupContext,
    mtm: MainThreadMarker,
    menu: Menu,
    app_name: &str,
    services_slot: &mut Option<Retained<NSMenu>>,
) -> (Retained<NSMenu>, Rc<RefCell<RetainedHandles>>) {
    let initial_title = menu.title.read();
    let ns_menu = NSMenu::initWithTitle(mtm.alloc(), &NSString::from_str(&initial_title));
    let handles = Rc::new(RefCell::new(RetainedHandles::new()));
    let slots: Rc<RefCell<Vec<MenuSlot>>> = Rc::new(RefCell::new(Vec::new()));

    // Populate static items in order, and register dynamic effects after
    // inserting preceding static items so slot offsets stay exact.
    let mut dynamic_entries: Vec<(usize, crate::widgets::MenuEntry)> = Vec::new();
    for entry in menu.entries {
        if matches!(entry, MenuEntry::Dynamic(_)) {
            let idx = slots.borrow().len();
            slots.borrow_mut().push(MenuSlot::Dynamic {
                items: Vec::new(),
                _handles: Rc::new(RefCell::new(RetainedHandles::new())),
            });
            dynamic_entries.push((idx, entry));
        } else {
            let items = {
                let mut h = handles.borrow_mut();
                build_entries_into_vec(
                    ctx,
                    mtm,
                    vec![entry],
                    app_name,
                    services_slot,
                    &mut h,
                    Some((&ns_menu, &slots)),
                )
            };
            for item in items {
                ns_menu.addItem(&item);
            }
        }
    }

    for (slot_index, entry) in dynamic_entries {
        let MenuEntry::Dynamic(section) = entry else {
            continue;
        };
        let parent_comp = ctx.component_id();
        let child_scope: Rc<RefCell<Option<ComponentId>>> = Rc::new(RefCell::new(None));
        let parent_menu = ns_menu.clone();
        let slots = slots.clone();
        let app_name_owned = app_name.to_string();
        let child_for_effect = child_scope.clone();
        ctx.create_effect(move |scope, _| {
            let next_entries = normalize_entries((section.build)(), false);
            if let Some(prev) = child_for_effect.borrow_mut().take() {
                scope.dispose_component(prev);
            }
            let start_offset: usize = {
                let mut slots_mut = slots.borrow_mut();
                let start = slots_mut[..slot_index].iter().map(MenuSlot::len).sum();
                if let MenuSlot::Dynamic { items, _handles } = &mut slots_mut[slot_index] {
                    for old in items.drain(..) {
                        parent_menu.removeItem(&old);
                    }
                    *_handles.borrow_mut() = RetainedHandles::new();
                }
                start
            };

            let new_handles = Rc::new(RefCell::new(RetainedHandles::new()));
            let (comp_id, new_items) = scope.setup_child(parent_comp, |child_ctx| {
                let mut dummy_services = None;
                let mut h = new_handles.borrow_mut();
                build_entries_into_vec(
                    child_ctx,
                    mtm,
                    next_entries,
                    &app_name_owned,
                    &mut dummy_services,
                    &mut h,
                    None,
                )
            });
            *child_for_effect.borrow_mut() = Some(comp_id);
            for (i, item) in new_items.iter().enumerate() {
                parent_menu.insertItem_atIndex(item, (start_offset + i) as isize);
            }
            if let MenuSlot::Dynamic { items, _handles } = &mut slots.borrow_mut()[slot_index] {
                *items = new_items;
                *_handles = new_handles;
            }
            normalize_separator_visibility(&parent_menu);
        });

        let scope_for_cleanup = ctx.scope();
        ctx.on_cleanup(move || {
            if let Some(prev) = child_scope.borrow_mut().take() {
                scope_for_cleanup.dispose_component(prev);
            }
        });
    }

    normalize_separator_visibility(&ns_menu);
    (ns_menu, handles)
}

impl MenuBarPlatform for super::platform::AppKit {
    fn mount_menu_bar(ctx: &mut SetupContext, menu_bar: MenuBar<Self>) {
        let mtm = MainThreadMarker::new().expect("MenuBar must mount on the main thread");
        let app_name = app_display_name();
        let resolved = resolve_macos_menu_bar(&menu_bar.into_spec(), &app_name);

        let main_menu = NSMenu::new(mtm);
        let handles = Rc::new(RefCell::new(RetainedHandles::new()));
        let mut windows_menu = None;
        let mut help_menu = None;
        let mut services_menu = None;

        // Index 0: synthesized macOS Application menu.
        let (app_ns_menu, app_handles) =
            build_ns_menu(ctx, mtm, resolved.app_menu, &app_name, &mut services_menu);
        let app_item = NSMenuItem::new(mtm);
        app_item.setSubmenu(Some(&app_ns_menu));
        main_menu.addItem(&app_item);
        {
            let mut h = handles.borrow_mut();
            h._submenus.push(app_ns_menu);
            h._nested.push(app_handles);
        }

        // Remaining top-level menus (File, Edit, View, Window, Help, ...).
        for menu in resolved.menus {
            let role = menu.role;
            let title_sig = menu.title.clone();
            let enabled_sig = menu.enabled.clone();
            let (ns_submenu, sub_handles) =
                build_ns_menu(ctx, mtm, menu, &app_name, &mut services_menu);
            let top_item = unsafe {
                NSMenuItem::initWithTitle_action_keyEquivalent(
                    mtm.alloc(),
                    &NSString::from_str(""),
                    None,
                    &NSString::from_str(""),
                )
            };
            top_item.setSubmenu(Some(&ns_submenu));

            let item_for_title = top_item.clone();
            let menu_for_title = ns_submenu.clone();
            ctx.create_effect(move |_, _| {
                let text = title_sig.read();
                let ns = NSString::from_str(&text);
                item_for_title.setTitle(&ns);
                menu_for_title.setTitle(&ns);
            });

            let item_for_enabled = top_item.clone();
            ctx.create_effect(move |_, _| {
                item_for_enabled.setEnabled(enabled_sig.read());
            });

            if role == MenuRole::Window && windows_menu.is_none() {
                windows_menu = Some(ns_submenu.clone());
            } else if role == MenuRole::Help && help_menu.is_none() {
                help_menu = Some(ns_submenu.clone());
            }

            main_menu.addItem(&top_item);
            let mut h = handles.borrow_mut();
            h._submenus.push(ns_submenu);
            h._nested.push(sub_handles);
        }

        let installed = InstalledAppKitMenu {
            main_menu,
            windows_menu,
            help_menu,
            services_menu,
            _handles: handles,
        };
        let id = NEXT_MENU_BAR_ID.fetch_add(1, Ordering::Relaxed);
        let host_window_ptr = ctx
            .use_context(&super::window::HOST_WINDOW)
            .map(|w| Retained::as_ptr(&w.read()) as usize);

        COORDINATOR.with(|coord| {
            let mut coord = coord.borrow_mut();
            if let Some(win_ptr) = host_window_ptr {
                coord
                    .window_stacks
                    .entry(win_ptr)
                    .or_default()
                    .push((id, installed));
                if coord.active_window.is_none() {
                    coord.active_window = Some(win_ptr);
                }
            } else {
                coord.app_stack.push((id, installed));
            }
        });
        sync_active_menu(mtm, false);

        ctx.on_cleanup(move || {
            let Some(mtm) = MainThreadMarker::new() else {
                return;
            };
            COORDINATOR.with(|coord| {
                let mut coord = coord.borrow_mut();
                if let Some(win_ptr) = host_window_ptr {
                    if let Some(stack) = coord.window_stacks.get_mut(&win_ptr) {
                        stack.retain(|(entry_id, _)| *entry_id != id);
                    }
                } else {
                    coord.app_stack.retain(|(entry_id, _)| *entry_id != id);
                }
                if coord.installed_id == Some(id) {
                    coord.installed_id = None;
                }
            });
            sync_active_menu(mtm, false);
        });
    }
}

impl DesktopPlatform for super::platform::AppKit {}
