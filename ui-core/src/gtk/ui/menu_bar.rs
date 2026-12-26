use crate::widgets::{
    DesktopPlatform, Key, KeyShortcut, Menu, MenuBar, MenuBarPlatform, MenuEntry, StandardMenuItem,
    combined_enabled, normalize_entries, resolve_standard_menu_bar,
};
use gtk4::{gio, glib, prelude::*};
use kale_core::{ComponentId, ContextKey, SetupContext, Signal, StoredSignal};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_ACTION_ID: AtomicU64 = AtomicU64::new(1);
static NEXT_MENU_BAR_ID: AtomicU64 = AtomicU64::new(1);

pub(super) static WINDOW_MENU_HOST: ContextKey<Rc<GtkWindowMenuHost>> = ContextKey::new();

struct InstalledWindowMenu {
    id: u64,
    bar: gtk4::PopoverMenuBar,
    active: StoredSignal<bool>,
}

pub(super) struct GtkWindowMenuHost {
    window: gtk4::ApplicationWindow,
    slot: gtk4::Box,
    stack: RefCell<Vec<InstalledWindowMenu>>,
}

impl GtkWindowMenuHost {
    pub(super) fn new(window: gtk4::ApplicationWindow, slot: gtk4::Box) -> Rc<Self> {
        let host = Rc::new(Self {
            window,
            slot,
            stack: RefCell::new(Vec::new()),
        });
        host.sync();
        host
    }

    fn push(&self, id: u64, menu_model: &gio::Menu, active: StoredSignal<bool>) {
        let bar = gtk4::PopoverMenuBar::from_model(Some(menu_model));
        bar.set_hexpand(true);
        self.stack
            .borrow_mut()
            .push(InstalledWindowMenu { id, bar, active });
        self.sync();
    }

    fn remove(&self, id: u64) {
        self.stack.borrow_mut().retain(|entry| entry.id != id);
        self.sync();
    }

    fn sync(&self) {
        while let Some(child) = self.slot.first_child() {
            self.slot.remove(&child);
        }
        let stack = self.stack.borrow();
        for entry in stack.iter() {
            entry
                .active
                .update_if_changes(stack.last().is_some_and(|top| top.id == entry.id));
        }
        if let Some(top) = stack.last() {
            self.window.set_show_menubar(false);
            self.slot.append(&top.bar);
            self.slot.set_visible(true);
        } else {
            self.slot.set_visible(false);
            let has_app_menu = APP_MENU_STACK.with(|s| !s.borrow().is_empty());
            self.window.set_show_menubar(has_app_menu);
        }
        if let Some(app) = self.window.application() {
            sync_app_actions(&app);
        }
    }
}

struct InstalledAppMenu {
    id: u64,
    menu: gio::Menu,
    active: StoredSignal<bool>,
}

thread_local! {
    static APP_MENU_STACK: RefCell<Vec<InstalledAppMenu>> = const { RefCell::new(Vec::new()) };
    static WINDOW_HOSTS: RefCell<Vec<std::rc::Weak<GtkWindowMenuHost>>> = const { RefCell::new(Vec::new()) };
}

pub(super) fn register_window_host(host: &Rc<GtkWindowMenuHost>) {
    WINDOW_HOSTS.with(|hosts| {
        let mut hosts = hosts.borrow_mut();
        hosts.retain(|w| w.strong_count() > 0);
        hosts.push(Rc::downgrade(host));
    });
}

// GTK application accelerators remain installed even when a window overrides
// the app bar. Keep only the visible bar's actions enabled.
fn sync_app_actions(app: &gtk4::Application) {
    let overridden = app
        .active_window()
        .and_then(|window| window.downcast::<gtk4::ApplicationWindow>().ok())
        .is_some_and(|window| !window.shows_menubar());
    APP_MENU_STACK.with(|stack| {
        let stack = stack.borrow();
        for entry in stack.iter() {
            entry.active.update_if_changes(
                !overridden && stack.last().is_some_and(|top| top.id == entry.id),
            );
        }
    });
}

fn sync_app_menubar(app: &gtk4::Application) {
    let top = APP_MENU_STACK.with(|stack| stack.borrow().last().map(|m| m.menu.clone()));
    app.set_menubar(top.as_ref());
    sync_app_actions(app);
    WINDOW_HOSTS.with(|hosts| {
        let mut hosts = hosts.borrow_mut();
        hosts.retain(|w| w.strong_count() > 0);
        for weak in hosts.iter() {
            if let Some(host) = weak.upgrade() {
                host.sync();
            }
        }
    });
}

#[derive(Clone)]
enum ActionTarget {
    App(gtk4::Application),
    Window(gtk4::ApplicationWindow),
}

impl ActionTarget {
    fn prefix(&self) -> &'static str {
        match self {
            Self::App(_) => "app",
            Self::Window(_) => "win",
        }
    }

    fn app(&self) -> Option<gtk4::Application> {
        match self {
            Self::App(app) => Some(app.clone()),
            Self::Window(win) => win.application(),
        }
    }

    fn add_action(&self, action: &gio::SimpleAction) {
        match self {
            Self::App(app) => app.add_action(action),
            Self::Window(win) => win.add_action(action),
        }
    }

    fn remove_action(&self, name: &str) {
        match self {
            Self::App(app) => app.remove_action(name),
            Self::Window(win) => win.remove_action(name),
        }
    }

    fn active_window(&self) -> Option<gtk4::Window> {
        match self {
            Self::Window(win) => Some(win.clone().upcast()),
            Self::App(app) => app
                .active_window()
                .or_else(|| app.windows().into_iter().next()),
        }
    }
}

fn next_action_name() -> String {
    let id = NEXT_ACTION_ID.fetch_add(1, Ordering::Relaxed);
    format!("kale-menu-{id}")
}

/// Escapes literal underscores so GTK does not treat them as mnemonic underlines.
fn escape_gtk_label(text: &str) -> String {
    text.replace('_', "__")
}

fn gtk_accel(shortcut: KeyShortcut) -> Option<String> {
    let mut out = String::new();
    if shortcut.modifiers.primary {
        out.push_str("<Primary>");
    }
    if shortcut.modifiers.shift {
        out.push_str("<Shift>");
    }
    if shortcut.modifiers.alt {
        out.push_str("<Alt>");
    }
    let key = match shortcut.key {
        Key::Char(ch) => match ch.to_ascii_lowercase() {
            c if c.is_ascii_alphanumeric() => c.to_string(),
            ',' => "comma".into(),
            '.' => "period".into(),
            '/' => "slash".into(),
            '\\' => "backslash".into(),
            '+' => "plus".into(),
            '-' => "minus".into(),
            '=' => "equal".into(),
            ' ' => "space".into(),
            '[' => "bracketleft".into(),
            ']' => "bracketright".into(),
            ';' => "semicolon".into(),
            '\'' => "apostrophe".into(),
            '`' => "grave".into(),
            _ => return None,
        },
        Key::Escape => "Escape".into(),
        Key::Enter => "Return".into(),
        Key::Backspace => "BackSpace".into(),
        Key::Delete => "Delete".into(),
        Key::Tab => "Tab".into(),
        Key::Up => "Up".into(),
        Key::Down => "Down".into(),
        Key::Left => "Left".into(),
        Key::Right => "Right".into(),
        Key::Home => "Home".into(),
        Key::End => "End".into(),
        Key::PageUp => "Page_Up".into(),
        Key::PageDown => "Page_Down".into(),
        Key::F(n) if (1..=12).contains(&n) => format!("F{n}"),
        Key::F(_) => return None,
    };
    out.push_str(&key);
    Some(out)
}

fn bind_accelerator(
    ctx: &SetupContext,
    target: &ActionTarget,
    detailed_name: &str,
    shortcut: Option<KeyShortcut>,
) {
    let Some(shortcut) = shortcut else {
        return;
    };
    let Some(accel) = gtk_accel(shortcut) else {
        return;
    };
    let Some(app) = target.app() else {
        return;
    };
    app.set_accels_for_action(detailed_name, &[&accel]);
    let detailed = detailed_name.to_string();
    ctx.on_cleanup(move || {
        app.set_accels_for_action(&detailed, &[]);
    });
}

fn register_action(
    ctx: &SetupContext,
    target: &ActionTarget,
    action: &gio::SimpleAction,
    name: &str,
    shortcut: Option<KeyShortcut>,
) -> String {
    target.add_action(action);
    let detailed = format!("{}.{name}", target.prefix());
    bind_accelerator(ctx, target, &detailed, shortcut);
    let target_cleanup = target.clone();
    let name_cleanup = name.to_string();
    ctx.on_cleanup(move || {
        target_cleanup.remove_action(&name_cleanup);
    });
    detailed
}

fn invoke_standard_action(target: &ActionTarget, kind: StandardMenuItem) {
    match kind {
        StandardMenuItem::Cut
        | StandardMenuItem::Copy
        | StandardMenuItem::Paste
        | StandardMenuItem::SelectAll
        | StandardMenuItem::Undo
        | StandardMenuItem::Redo => {
            let action_name = match kind {
                StandardMenuItem::Cut => "clipboard.cut",
                StandardMenuItem::Copy => "clipboard.copy",
                StandardMenuItem::Paste => "clipboard.paste",
                StandardMenuItem::SelectAll => "selection.select-all",
                StandardMenuItem::Undo => "text.undo",
                StandardMenuItem::Redo => "text.redo",
                _ => return,
            };
            if let Some(window) = target.active_window()
                && let Some(focus) = GtkWindowExt::focus(&window)
            {
                if let Some(view) = focus.downcast_ref::<gtk4::TextView>() {
                    // TextView exposes these as action signals and buffer methods.
                    match kind {
                        StandardMenuItem::Cut => view.emit_cut_clipboard(),
                        StandardMenuItem::Copy => view.emit_copy_clipboard(),
                        StandardMenuItem::Paste => view.emit_paste_clipboard(),
                        StandardMenuItem::SelectAll => view.emit_select_all(true),
                        StandardMenuItem::Undo => view.buffer().undo(),
                        StandardMenuItem::Redo => view.buffer().redo(),
                        _ => unreachable!(),
                    }
                } else {
                    let _ = focus.activate_action(action_name, None);
                }
            }
        }
        StandardMenuItem::CloseWindow => {
            if let Some(window) = target.active_window() {
                window.close();
            }
        }
        StandardMenuItem::Minimize => {
            if let Some(window) = target.active_window() {
                window.minimize();
            }
        }
        StandardMenuItem::Zoom => {
            if let Some(window) = target.active_window() {
                if window.is_maximized() {
                    window.unmaximize();
                } else {
                    window.maximize();
                }
            }
        }
        StandardMenuItem::ToggleFullscreen => {
            if let Some(window) = target.active_window() {
                if window.is_fullscreen() {
                    window.unfullscreen();
                } else {
                    window.fullscreen();
                }
            }
        }
        StandardMenuItem::Quit => crate::gtk::stop_app(),
        StandardMenuItem::About => {
            let dialog = gtk4::AboutDialog::new();
            if let Some(window) = target.active_window() {
                dialog.set_transient_for(Some(&window));
                if let Some(title) = window.title() {
                    dialog.set_program_name(Some(&title));
                }
            }
            dialog.present();
        }
        StandardMenuItem::Preferences
        | StandardMenuItem::Hide
        | StandardMenuItem::HideOthers
        | StandardMenuItem::ShowAll
        | StandardMenuItem::Services => {}
    }
}

fn replace_item_in_section(section: &gio::Menu, index: i32, item: &gio::MenuItem) {
    if index >= 0 && index < section.n_items() {
        section.remove(index);
        section.insert_item(index, item);
    }
}

fn populate_menu(
    ctx: &SetupContext,
    target: &ActionTarget,
    parent: &gio::Menu,
    parent_enabled: Rc<dyn Signal<Value = bool>>,
    entries: Vec<MenuEntry>,
) {
    let mut current_section: Option<gio::Menu> = None;

    let ensure_section = |current: &mut Option<gio::Menu>| -> gio::Menu {
        if let Some(sec) = current {
            sec.clone()
        } else {
            let sec = gio::Menu::new();
            parent.append_section(None, &sec);
            *current = Some(sec.clone());
            sec
        }
    };

    for entry in entries {
        match entry {
            MenuEntry::Separator => {
                current_section = None;
            }
            MenuEntry::Action(action_spec) => {
                let section = ensure_section(&mut current_section);
                let name = next_action_name();
                let gio_action = gio::SimpleAction::new(&name, None);
                let spec_for_cb = action_spec.clone();
                gio_action.connect_activate(move |_, _| spec_for_cb.invoke());
                let detailed =
                    register_action(ctx, target, &gio_action, &name, action_spec.shortcut);

                let enabled_sig = combined_enabled(&parent_enabled, action_spec.enabled.clone());
                let action_for_enabled = gio_action.clone();
                ctx.create_effect(move |_, _| {
                    action_for_enabled.set_enabled(enabled_sig.read());
                });

                let idx = section.n_items();
                let initial_title = escape_gtk_label(&action_spec.title.read());
                let item = gio::MenuItem::new(Some(&initial_title), Some(&detailed));
                section.append_item(&item);

                let title_sig = action_spec.title.clone();
                let section_for_title = section.clone();
                let detailed_for_title = detailed;
                let first = std::cell::Cell::new(true);
                ctx.create_effect(move |_, _| {
                    let next = escape_gtk_label(&title_sig.read());
                    if first.replace(false) {
                        return;
                    }
                    let updated = gio::MenuItem::new(Some(&next), Some(&detailed_for_title));
                    replace_item_in_section(&section_for_title, idx, &updated);
                });
            }
            MenuEntry::Toggle(toggle_spec) => {
                let section = ensure_section(&mut current_section);
                let name = next_action_name();
                let initial_checked = toggle_spec.checked.read();
                let gio_action =
                    gio::SimpleAction::new_stateful(&name, None, &initial_checked.to_variant());
                let spec_for_cb = toggle_spec.clone();
                gio_action.connect_activate(move |_, _| spec_for_cb.toggle());
                let detailed =
                    register_action(ctx, target, &gio_action, &name, toggle_spec.shortcut);

                let checked_sig = toggle_spec.checked.clone();
                let action_for_checked = gio_action.clone();
                ctx.create_effect(move |_, _| {
                    action_for_checked.set_state(&checked_sig.read().to_variant());
                });

                let enabled_sig = combined_enabled(&parent_enabled, toggle_spec.enabled.clone());
                let action_for_enabled = gio_action.clone();
                ctx.create_effect(move |_, _| {
                    action_for_enabled.set_enabled(enabled_sig.read());
                });

                let idx = section.n_items();
                let initial_title = escape_gtk_label(&toggle_spec.title.read());
                let item = gio::MenuItem::new(Some(&initial_title), Some(&detailed));
                section.append_item(&item);

                let title_sig = toggle_spec.title.clone();
                let section_for_title = section.clone();
                let detailed_for_title = detailed;
                let first = std::cell::Cell::new(true);
                ctx.create_effect(move |_, _| {
                    let next = escape_gtk_label(&title_sig.read());
                    if first.replace(false) {
                        return;
                    }
                    let updated = gio::MenuItem::new(Some(&next), Some(&detailed_for_title));
                    replace_item_in_section(&section_for_title, idx, &updated);
                });
            }
            MenuEntry::RadioGroup(group_spec) => {
                let section = ensure_section(&mut current_section);
                let group = Rc::new(group_spec);
                let name = next_action_name();
                let initial_state = group
                    .selected
                    .read()
                    .map(|i| i.to_string())
                    .unwrap_or_default();
                let gio_action = gio::SimpleAction::new_stateful(
                    &name,
                    Some(glib::VariantTy::STRING),
                    &initial_state.to_variant(),
                );
                let group_for_cb = group.clone();
                gio_action.connect_activate(move |_, param| {
                    if let Some(val) = param.and_then(|p| p.get::<String>())
                        && let Ok(index) = val.parse::<usize>()
                    {
                        group_for_cb.select(index);
                    }
                });
                let base_detailed = register_action(ctx, target, &gio_action, &name, None);

                let selected_sig = group.selected.clone();
                let action_for_state = gio_action.clone();
                ctx.create_effect(move |_, _| {
                    let state = selected_sig
                        .read()
                        .map(|i| i.to_string())
                        .unwrap_or_default();
                    action_for_state.set_state(&state.to_variant());
                });

                let enabled_sig = combined_enabled(&parent_enabled, group.enabled.clone());
                let action_for_enabled = gio_action.clone();
                ctx.create_effect(move |_, _| {
                    action_for_enabled.set_enabled(enabled_sig.read());
                });

                for (option_idx, option) in group.options.iter().enumerate() {
                    let idx = section.n_items();
                    let target_value = option_idx.to_string().to_variant();
                    let initial_title = escape_gtk_label(&option.title.read());
                    let item = gio::MenuItem::new(Some(&initial_title), None);
                    item.set_action_and_target_value(Some(&base_detailed), Some(&target_value));
                    section.append_item(&item);

                    let base_detailed = base_detailed.clone();
                    let title_sig = option.title.clone();
                    let section_for_title = section.clone();
                    let first = std::cell::Cell::new(true);
                    ctx.create_effect(move |_, _| {
                        let next = escape_gtk_label(&title_sig.read());
                        if first.replace(false) {
                            return;
                        }
                        let updated = gio::MenuItem::new(Some(&next), None);
                        updated
                            .set_action_and_target_value(Some(&base_detailed), Some(&target_value));
                        replace_item_in_section(&section_for_title, idx, &updated);
                    });
                }
            }
            MenuEntry::Submenu(submenu) => {
                let section = ensure_section(&mut current_section);
                let sub_model = gio::Menu::new();
                populate_menu(
                    ctx,
                    target,
                    &sub_model,
                    combined_enabled(&parent_enabled, submenu.enabled),
                    submenu.entries,
                );

                let idx = section.n_items();
                let initial_title = escape_gtk_label(&submenu.title.read());
                let item = gio::MenuItem::new_submenu(Some(&initial_title), &sub_model);
                section.append_item(&item);

                let title_sig = submenu.title.clone();
                let section_for_title = section.clone();
                let sub_for_title = sub_model;
                let first = std::cell::Cell::new(true);
                ctx.create_effect(move |_, _| {
                    let next = escape_gtk_label(&title_sig.read());
                    if first.replace(false) {
                        return;
                    }
                    let updated = gio::MenuItem::new_submenu(Some(&next), &sub_for_title);
                    replace_item_in_section(&section_for_title, idx, &updated);
                });
            }
            MenuEntry::Standard(std_item) => {
                if std_item.kind.is_macos_only() {
                    continue;
                }
                let section = ensure_section(&mut current_section);
                let name = next_action_name();
                let gio_action = gio::SimpleAction::new(&name, None);
                let target_for_cb = target.clone();
                let kind = std_item.kind;
                gio_action
                    .connect_activate(move |_, _| invoke_standard_action(&target_for_cb, kind));
                // Do not steal Ctrl+C/V/X/A/Z globally via app accels so native
                // text inputs keep handling editing keys natively, while clicking
                // the menu item dispatches to the focused widget.
                let shortcut = match kind {
                    StandardMenuItem::Preferences
                    | StandardMenuItem::Cut
                    | StandardMenuItem::Copy
                    | StandardMenuItem::Paste
                    | StandardMenuItem::SelectAll
                    | StandardMenuItem::Undo
                    | StandardMenuItem::Redo => None,
                    _ => kind.default_shortcut(),
                };
                let detailed = register_action(ctx, target, &gio_action, &name, shortcut);
                let enabled = parent_enabled.clone();
                ctx.create_effect(move |_, _| {
                    gio_action.set_enabled(kind != StandardMenuItem::Preferences && enabled.read())
                });

                let idx = section.n_items();
                let initial_title = escape_gtk_label(
                    &std_item
                        .title
                        .as_ref()
                        .map(|s| s.read())
                        .unwrap_or_else(|| kind.default_title(None)),
                );
                let item = gio::MenuItem::new(Some(&initial_title), Some(&detailed));
                section.append_item(&item);

                if let Some(title_sig) = std_item.title {
                    let section_for_title = section.clone();
                    let detailed_for_title = detailed;
                    let first = std::cell::Cell::new(true);
                    ctx.create_effect(move |_, _| {
                        let next = escape_gtk_label(&title_sig.read());
                        if first.replace(false) {
                            return;
                        }
                        let updated = gio::MenuItem::new(Some(&next), Some(&detailed_for_title));
                        replace_item_in_section(&section_for_title, idx, &updated);
                    });
                }
            }
            MenuEntry::Dynamic(dynamic_section) => {
                // Dedicated subsection so dynamic rebuilds never disturb siblings.
                current_section = None;
                let dyn_menu = gio::Menu::new();
                parent.append_section(None, &dyn_menu);

                let parent_comp = ctx.component_id();
                let child_scope: Rc<RefCell<Option<ComponentId>>> = Rc::new(RefCell::new(None));
                let parent_enabled = parent_enabled.clone();
                let target_for_effect = target.clone();
                let child_for_effect = child_scope.clone();
                ctx.create_effect(move |scope, _| {
                    let entries = normalize_entries((dynamic_section.build)(), true);
                    if let Some(prev) = child_for_effect.borrow_mut().take() {
                        scope.dispose_component(prev);
                    }
                    dyn_menu.remove_all();
                    let (id, ()) = scope.setup_child(parent_comp, |child_ctx| {
                        populate_menu(
                            child_ctx,
                            &target_for_effect,
                            &dyn_menu,
                            parent_enabled.clone(),
                            entries,
                        );
                    });
                    *child_for_effect.borrow_mut() = Some(id);
                });

                let scope_for_cleanup = ctx.scope();
                ctx.on_cleanup(move || {
                    if let Some(prev) = child_scope.borrow_mut().take() {
                        scope_for_cleanup.dispose_component(prev);
                    }
                });
            }
        }
    }
}

fn build_top_level_menu_bar(
    ctx: &SetupContext,
    target: &ActionTarget,
    active: Rc<dyn Signal<Value = bool>>,
    menus: Vec<Menu>,
) -> gio::Menu {
    let bar = gio::Menu::new();
    for menu in menus {
        let sub_model = gio::Menu::new();
        populate_menu(
            ctx,
            target,
            &sub_model,
            combined_enabled(&active, menu.enabled),
            menu.entries,
        );

        let idx = bar.n_items();
        let initial_title = escape_gtk_label(&menu.title.read());
        let item = gio::MenuItem::new_submenu(Some(&initial_title), &sub_model);
        bar.append_item(&item);

        let title_sig = menu.title.clone();
        let bar_for_title = bar.clone();
        let sub_for_title = sub_model;
        let first = std::cell::Cell::new(true);
        ctx.create_effect(move |_, _| {
            let next = escape_gtk_label(&title_sig.read());
            if first.replace(false) {
                return;
            }
            let updated = gio::MenuItem::new_submenu(Some(&next), &sub_for_title);
            replace_item_in_section(&bar_for_title, idx, &updated);
        });
    }
    bar
}

impl MenuBarPlatform for super::platform::Gtk {
    fn mount_menu_bar(ctx: &mut SetupContext, menu_bar: MenuBar<Self>) {
        let menus = resolve_standard_menu_bar(&menu_bar.into_spec());
        let id = NEXT_MENU_BAR_ID.fetch_add(1, Ordering::Relaxed);
        let active = ctx.create_signal(true);

        if let Some(host) = ctx.use_context(&WINDOW_MENU_HOST).map(|s| s.read()) {
            let target = ActionTarget::Window(host.window.clone());
            let model = build_top_level_menu_bar(ctx, &target, Rc::new(active.clone()), menus);
            host.push(id, &model, active);
            ctx.on_cleanup(move || {
                host.remove(id);
            });
            return;
        }

        let Some(app) =
            gio::Application::default().and_then(|a| a.downcast::<gtk4::Application>().ok())
        else {
            tracing::warn!("MenuBar mounted outside gtk::Application::activate; ignoring");
            return;
        };

        let target = ActionTarget::App(app.clone());
        let model = build_top_level_menu_bar(ctx, &target, Rc::new(active.clone()), menus);
        APP_MENU_STACK.with(|stack| {
            stack.borrow_mut().push(InstalledAppMenu {
                id,
                menu: model,
                active,
            });
        });
        let active_window_handler = app.connect_active_window_notify(sync_app_actions);
        sync_app_menubar(&app);

        ctx.on_cleanup(move || {
            app.disconnect(active_window_handler);
            APP_MENU_STACK.with(|stack| {
                stack.borrow_mut().retain(|entry| entry.id != id);
            });
            sync_app_menubar(&app);
        });
    }
}

impl DesktopPlatform for super::platform::Gtk {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_action_names_are_valid_for_gio_accelerators() {
        let name = next_action_name();
        for prefix in ["win", "app"] {
            let detailed = format!("{prefix}.{name}");
            assert!(gio::Action::name_is_valid(&detailed));
        }
    }
}
