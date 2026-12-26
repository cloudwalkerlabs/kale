use crate::widgets::{
    DesktopPlatform, KeyShortcut, MenuBar, MenuBarPlatform, MenuBarSpec, MenuEntry,
    ShortcutRegistry, StandardMenuItem, combined_enabled, resolve_standard_menu_bar,
};
use kale_core::{ComponentId, ContextKey, SetupContext, Signal, StoredSignal};
use naui_winui3::Microsoft::UI::Windowing::{
    AppWindowPresenterKind, OverlappedPresenter, OverlappedPresenterState,
};
use naui_winui3::Microsoft::UI::Xaml::Controls::Primitives::FlyoutPlacementMode;
use naui_winui3::Microsoft::UI::Xaml::Controls::{
    Border, Button as XamlButton, ContentDialog, MenuFlyout, MenuFlyoutItem, MenuFlyoutItemBase,
    MenuFlyoutSeparator, MenuFlyoutSubItem, Orientation, StackPanel, TextBox, ToggleMenuFlyoutItem,
};
use naui_winui3::Microsoft::UI::Xaml::Media::SolidColorBrush;
use naui_winui3::Microsoft::UI::Xaml::{
    Application, RoutedEventHandler, Thickness, UIElement, Visibility, Window as XamlWindow,
};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use windows::Foundation::PropertyValue;
use windows_collections::IVector;
use windows_core::Interface;

static NEXT_MENU_BAR_ID: AtomicU64 = AtomicU64::new(1);

pub(super) static WINDOW_MENU_HOST: ContextKey<Rc<WinUiWindowMenuHost>> = ContextKey::new();
pub(super) static APP_MENU_REVISION: ContextKey<StoredSignal<u64>> = ContextKey::new();

thread_local! {
    static MENU_BAR_ACTIONS: RefCell<HashMap<usize, Rc<dyn Fn()>>> = RefCell::new(HashMap::new());
    static NEXT_ACTION_ID: Cell<usize> = const { Cell::new(1) };
    static APP_MENU_SPECS: RefCell<Vec<(u64, MenuBarSpec)>> = const { RefCell::new(Vec::new()) };
    static FOCUSED_TEXTBOXES: RefCell<HashMap<usize, TextBox>> = RefCell::new(HashMap::new());
}

pub(super) fn note_focused_textbox(textbox: &TextBox) {
    // Opening a flyout moves focus away from the editor. Keep the last editor
    // for each window so activating a second window cannot redirect edit commands.
    if let Ok(root) = textbox.XamlRoot() {
        FOCUSED_TEXTBOXES.with(|boxes| {
            boxes
                .borrow_mut()
                .insert(super::com_identity(&root), textbox.clone());
        });
    }
}

pub(super) fn clear_focused_textbox(textbox: &TextBox) {
    FOCUSED_TEXTBOXES.with(|boxes| {
        boxes.borrow_mut().retain(|_, current| current != textbox);
    });
}

fn register_action(ctx: &SetupContext, cb: impl Fn() + 'static) -> usize {
    let id = NEXT_ACTION_ID.with(|next| next.replace(next.get() + 1));
    MENU_BAR_ACTIONS.with(|map| map.borrow_mut().insert(id, Rc::new(cb)));
    ctx.on_cleanup(move || {
        MENU_BAR_ACTIONS.with(|map| map.borrow_mut().remove(&id));
    });
    id
}

fn fire_action(id: usize) {
    let cb = MENU_BAR_ACTIONS.with(|map| map.borrow().get(&id).cloned());
    if let Some(cb) = cb {
        cb();
    }
}

struct InstalledWindowMenu {
    id: u64,
    bar: Border,
}

pub(super) struct WinUiWindowMenuHost {
    window: XamlWindow,
    slot: Border,
    shortcuts: Rc<ShortcutRegistry>,
    stack: RefCell<Vec<InstalledWindowMenu>>,
    window_override_rev: StoredSignal<u64>,
    fallback_bar: RefCell<Option<Border>>,
}

impl WinUiWindowMenuHost {
    pub(super) fn new(
        ctx: &SetupContext,
        window: XamlWindow,
        slot: Border,
        shortcuts: Rc<ShortcutRegistry>,
    ) -> Rc<Self> {
        let window_override_rev = ctx.create_signal(0u64);
        let host = Rc::new(Self {
            window,
            slot,
            shortcuts,
            stack: RefCell::new(Vec::new()),
            window_override_rev,
            fallback_bar: RefCell::new(None),
        });

        // Subscribe to app-level menu bar specs so windows without their own
        // window-scoped MenuBar automatically instantiate and dispose an
        // independent WinUI menu bar control.
        let app_rev = ctx.use_context(&APP_MENU_REVISION);
        let parent_comp = ctx.component_id();
        let fallback_scope: Rc<RefCell<Option<ComponentId>>> = Rc::new(RefCell::new(None));
        let host_for_effect = host.clone();
        let fallback_for_effect = fallback_scope.clone();
        ctx.create_effect(move |scope, _| {
            let _ = host_for_effect.window_override_rev.read();
            if let Some(app_rev) = &app_rev {
                let _ = app_rev.read();
            }

            if let Some(prev) = fallback_for_effect.borrow_mut().take() {
                scope.dispose_component(prev);
            }
            *host_for_effect.fallback_bar.borrow_mut() = None;

            if !host_for_effect.stack.borrow().is_empty() {
                host_for_effect.sync_slot();
                return;
            }

            let app_spec = APP_MENU_SPECS.with(|specs| specs.borrow().last().cloned());
            if let Some((id, spec)) = app_spec {
                let host_for_build = host_for_effect.clone();
                let (comp_id, bar) = scope.setup_child(parent_comp, |child_ctx| {
                    build_xaml_menu_bar(child_ctx, &host_for_build, id, spec)
                });
                *fallback_for_effect.borrow_mut() = Some(comp_id);
                *host_for_effect.fallback_bar.borrow_mut() = Some(bar);
            }
            host_for_effect.sync_slot();
        });

        let scope_for_cleanup = ctx.scope();
        ctx.on_cleanup(move || {
            if let Some(prev) = fallback_scope.borrow_mut().take() {
                scope_for_cleanup.dispose_component(prev);
            }
        });

        host
    }

    fn push(&self, id: u64, bar: Border) {
        self.stack
            .borrow_mut()
            .push(InstalledWindowMenu { id, bar });
        let next = self.window_override_rev.read().wrapping_add(1);
        self.window_override_rev.update(next);
        self.sync_slot();
    }

    fn remove(&self, id: u64) {
        self.stack.borrow_mut().retain(|entry| entry.id != id);
        let next = self.window_override_rev.read().wrapping_add(1);
        self.window_override_rev.update(next);
        self.sync_slot();
    }

    fn sync_slot(&self) {
        let active_bar = self
            .stack
            .borrow()
            .last()
            .map(|entry| entry.bar.clone())
            .or_else(|| self.fallback_bar.borrow().clone());
        if let Some(bar) = active_bar {
            if let Ok(el) = bar.cast::<UIElement>() {
                super::ignore_error(self.slot.SetChild(&el));
                super::ignore_error(self.slot.SetVisibility(Visibility::Visible));
            }
        } else {
            super::ignore_error(self.slot.SetChild(None::<&UIElement>));
            super::ignore_error(self.slot.SetVisibility(Visibility::Collapsed));
        }
    }
}

fn attach_shortcut(
    ctx: &SetupContext,
    host: &Rc<WinUiWindowMenuHost>,
    shortcut: Option<KeyShortcut>,
    enabled: Rc<dyn Signal<Value = bool>>,
    on_invoke: Rc<dyn Fn()>,
) {
    let Some(shortcut) = shortcut else {
        return;
    };
    let active = ctx
        .use_context(&crate::widgets::SHORTCUT_ACTIVE)
        .map(|s| s.read());
    let registry = host.shortcuts.clone();
    let id = registry.register_fallback(
        shortcut,
        Rc::new(move || {
            if active.as_ref().is_none_or(|active| active()) && enabled.read() {
                on_invoke();
                true
            } else {
                false
            }
        }),
    );
    ctx.on_cleanup(move || registry.unregister(id));
}

fn invoke_standard_item(window: &XamlWindow, kind: StandardMenuItem) {
    match kind {
        StandardMenuItem::Cut
        | StandardMenuItem::Copy
        | StandardMenuItem::Paste
        | StandardMenuItem::SelectAll
        | StandardMenuItem::Undo
        | StandardMenuItem::Redo => {
            let Ok(root) = window.Content().and_then(|content| content.XamlRoot()) else {
                return;
            };
            let textbox = FOCUSED_TEXTBOXES
                .with(|boxes| boxes.borrow().get(&super::com_identity(&root)).cloned());
            if let Some(tb) = textbox {
                match kind {
                    StandardMenuItem::Cut => super::ignore_error(tb.CutSelectionToClipboard()),
                    StandardMenuItem::Copy => super::ignore_error(tb.CopySelectionToClipboard()),
                    StandardMenuItem::Paste => super::ignore_error(tb.PasteFromClipboard()),
                    StandardMenuItem::SelectAll => super::ignore_error(tb.SelectAll()),
                    StandardMenuItem::Undo => super::ignore_error(tb.Undo()),
                    StandardMenuItem::Redo => super::ignore_error(tb.Redo()),
                    _ => {}
                }
            }
        }
        StandardMenuItem::CloseWindow => {
            super::ignore_error(window.Close());
        }
        StandardMenuItem::Minimize => {
            if let Ok(app_window) = window.AppWindow()
                && let Ok(presenter) = app_window.Presenter()
                && let Ok(overlapped) = presenter.cast::<OverlappedPresenter>()
            {
                super::ignore_error(overlapped.Minimize());
            }
        }
        StandardMenuItem::Zoom => {
            if let Ok(app_window) = window.AppWindow()
                && let Ok(presenter) = app_window.Presenter()
                && let Ok(overlapped) = presenter.cast::<OverlappedPresenter>()
            {
                if overlapped.State().ok() == Some(OverlappedPresenterState::Maximized) {
                    super::ignore_error(overlapped.Restore());
                } else {
                    super::ignore_error(overlapped.Maximize());
                }
            }
        }
        StandardMenuItem::ToggleFullscreen => {
            if let Ok(app_window) = window.AppWindow() {
                let is_fullscreen = app_window.Presenter().and_then(|p| p.Kind()).ok()
                    == Some(AppWindowPresenterKind::FullScreen);
                let next = if is_fullscreen {
                    AppWindowPresenterKind::Default
                } else {
                    AppWindowPresenterKind::FullScreen
                };
                super::ignore_error(app_window.SetPresenterByKind(next));
            }
        }
        StandardMenuItem::Quit => {
            if let Ok(app) = Application::Current() {
                super::ignore_error(app.Exit());
            }
        }
        StandardMenuItem::About => {
            if let Ok(content) = window.Content()
                && let Ok(xaml_root) = content.XamlRoot()
                && let Ok(dialog) = ContentDialog::new()
            {
                super::ignore_error(dialog.SetXamlRoot(&xaml_root));
                let title = window
                    .Title()
                    .map(|t| t.to_string())
                    .unwrap_or_else(|_| "About".into());
                if let Ok(val) =
                    PropertyValue::CreateString(&super::hstring(format!("About {title}")))
                {
                    super::ignore_error(dialog.SetTitle(&val));
                }
                super::ignore_error(dialog.SetCloseButtonText(&super::hstring("OK")));
                let _ = dialog.ShowAsync();
            }
        }
        StandardMenuItem::Preferences
        | StandardMenuItem::Hide
        | StandardMenuItem::HideOthers
        | StandardMenuItem::ShowAll
        | StandardMenuItem::Services => {}
    }
}

enum WinUiMenuSlot {
    Static(usize),
    Dynamic(usize),
}

impl WinUiMenuSlot {
    fn len(&self) -> usize {
        match self {
            Self::Static(n) | Self::Dynamic(n) => *n,
        }
    }
}

fn normalize_separator_visibility(items: &IVector<MenuFlyoutItemBase>) {
    let count = items.Size().unwrap_or(0);
    let mut saw_visible_non_sep = false;
    let mut last_visible_sep: Option<MenuFlyoutItemBase> = None;

    for i in 0..count {
        let Ok(item) = items.GetAt(i) else {
            continue;
        };
        if item.cast::<MenuFlyoutSeparator>().is_ok() {
            if !saw_visible_non_sep || last_visible_sep.is_some() {
                super::ignore_error(item.SetVisibility(Visibility::Collapsed));
            } else {
                super::ignore_error(item.SetVisibility(Visibility::Visible));
                last_visible_sep = Some(item);
            }
        } else if item.Visibility().ok() != Some(Visibility::Collapsed) {
            saw_visible_non_sep = true;
            last_visible_sep = None;
        }
    }

    if let Some(trailing) = last_visible_sep {
        super::ignore_error(trailing.SetVisibility(Visibility::Collapsed));
    }
}

fn build_flyout_entries(
    ctx: &SetupContext,
    host: &Rc<WinUiWindowMenuHost>,
    parent_enabled: Rc<dyn Signal<Value = bool>>,
    entries: Vec<MenuEntry>,
) -> Vec<MenuFlyoutItemBase> {
    let mut out = Vec::new();
    for entry in entries {
        match entry {
            MenuEntry::Action(action) => {
                let item = MenuFlyoutItem::new().expect("failed to create MenuFlyoutItem");
                let item_for_title = item.clone();
                let title_sig = action.title.clone();
                ctx.create_effect(move |_, _| {
                    super::ignore_error(item_for_title.SetText(&super::hstring(title_sig.read())));
                });
                let item_for_enabled = item.clone();
                let enabled_sig = action.enabled.clone();
                ctx.create_effect(move |_, _| {
                    super::ignore_error(item_for_enabled.SetIsEnabled(enabled_sig.read()));
                });
                if let Some(shortcut) = action.shortcut {
                    super::ignore_error(item.SetKeyboardAcceleratorTextOverride(&super::hstring(
                        shortcut.display_label(),
                    )));
                    let action_for_accel = action.clone();
                    attach_shortcut(
                        ctx,
                        host,
                        Some(shortcut),
                        combined_enabled(&parent_enabled, action.enabled.clone()),
                        Rc::new(move || action_for_accel.invoke()),
                    );
                }
                let action_for_click = action.clone();
                let id = register_action(ctx, move || action_for_click.invoke());
                let _ = item.Click(&RoutedEventHandler::new(move |_, _| {
                    fire_action(id);
                    Ok(())
                }));
                if let Ok(base) = item.cast::<MenuFlyoutItemBase>() {
                    out.push(base);
                }
            }
            MenuEntry::Toggle(toggle) => {
                let item =
                    ToggleMenuFlyoutItem::new().expect("failed to create ToggleMenuFlyoutItem");
                let item_for_title = item.clone();
                let title_sig = toggle.title.clone();
                ctx.create_effect(move |_, _| {
                    super::ignore_error(item_for_title.SetText(&super::hstring(title_sig.read())));
                });
                let item_for_checked = item.clone();
                let checked_sig = toggle.checked.clone();
                ctx.create_effect(move |_, _| {
                    super::ignore_error(item_for_checked.SetIsChecked(checked_sig.read()));
                });
                let item_for_enabled = item.clone();
                let enabled_sig = toggle.enabled.clone();
                ctx.create_effect(move |_, _| {
                    super::ignore_error(item_for_enabled.SetIsEnabled(enabled_sig.read()));
                });
                if let Some(shortcut) = toggle.shortcut {
                    super::ignore_error(item.SetKeyboardAcceleratorTextOverride(&super::hstring(
                        shortcut.display_label(),
                    )));
                    let toggle_for_accel = toggle.clone();
                    attach_shortcut(
                        ctx,
                        host,
                        Some(shortcut),
                        combined_enabled(&parent_enabled, toggle.enabled.clone()),
                        Rc::new(move || toggle_for_accel.toggle()),
                    );
                }
                let toggle_for_click = toggle.clone();
                let item_for_sync = item.clone();
                let id = register_action(ctx, move || {
                    toggle_for_click.toggle();
                    super::ignore_error(
                        item_for_sync.SetIsChecked(toggle_for_click.checked.read()),
                    );
                });
                let _ = item.Click(&RoutedEventHandler::new(move |_, _| {
                    fire_action(id);
                    Ok(())
                }));
                if let Ok(base) = item.cast::<MenuFlyoutItemBase>() {
                    out.push(base);
                }
            }
            MenuEntry::RadioGroup(group) => {
                let group = Rc::new(group);
                for (index, option) in group.options.iter().enumerate() {
                    let item =
                        ToggleMenuFlyoutItem::new().expect("failed to create ToggleMenuFlyoutItem");
                    let item_for_title = item.clone();
                    let title_sig = option.title.clone();
                    ctx.create_effect(move |_, _| {
                        super::ignore_error(
                            item_for_title.SetText(&super::hstring(title_sig.read())),
                        );
                    });
                    let item_for_checked = item.clone();
                    let selected_sig = group.selected.clone();
                    ctx.create_effect(move |_, _| {
                        super::ignore_error(
                            item_for_checked.SetIsChecked(selected_sig.read() == Some(index)),
                        );
                    });
                    let item_for_enabled = item.clone();
                    let enabled_sig = group.enabled.clone();
                    ctx.create_effect(move |_, _| {
                        super::ignore_error(item_for_enabled.SetIsEnabled(enabled_sig.read()));
                    });
                    let group_for_click = group.clone();
                    let item_for_sync = item.clone();
                    let id = register_action(ctx, move || {
                        group_for_click.select(index);
                        super::ignore_error(
                            item_for_sync
                                .SetIsChecked(group_for_click.selected.read() == Some(index)),
                        );
                    });
                    let _ = item.Click(&RoutedEventHandler::new(move |_, _| {
                        fire_action(id);
                        Ok(())
                    }));
                    if let Ok(base) = item.cast::<MenuFlyoutItemBase>() {
                        out.push(base);
                    }
                }
            }
            MenuEntry::Submenu(submenu) => {
                let sub = MenuFlyoutSubItem::new().expect("failed to create MenuFlyoutSubItem");
                let sub_for_title = sub.clone();
                let title_sig = submenu.title.clone();
                ctx.create_effect(move |_, _| {
                    super::ignore_error(sub_for_title.SetText(&super::hstring(title_sig.read())));
                });
                let sub_for_enabled = sub.clone();
                let enabled_sig = submenu.enabled.clone();
                ctx.create_effect(move |_, _| {
                    super::ignore_error(sub_for_enabled.SetIsEnabled(enabled_sig.read()));
                });
                if let Ok(items_vec) = sub.Items() {
                    populate_flyout_items(
                        ctx,
                        host,
                        &items_vec,
                        combined_enabled(&parent_enabled, submenu.enabled),
                        submenu.entries,
                    );
                }
                if let Ok(base) = sub.cast::<MenuFlyoutItemBase>() {
                    out.push(base);
                }
            }
            MenuEntry::Separator => {
                if let Ok(sep) = MenuFlyoutSeparator::new()
                    && let Ok(base) = sep.cast::<MenuFlyoutItemBase>()
                {
                    out.push(base);
                }
            }
            MenuEntry::Standard(std_item) => {
                if std_item.kind.is_macos_only() {
                    continue;
                }
                let item = MenuFlyoutItem::new().expect("failed to create MenuFlyoutItem");
                let kind = std_item.kind;
                if let Some(title_sig) = std_item.title {
                    let item_for_title = item.clone();
                    ctx.create_effect(move |_, _| {
                        super::ignore_error(
                            item_for_title.SetText(&super::hstring(title_sig.read())),
                        );
                    });
                } else {
                    super::ignore_error(item.SetText(&super::hstring(kind.default_title(None))));
                }
                if kind == StandardMenuItem::Preferences {
                    super::ignore_error(item.SetIsEnabled(false));
                }
                let win_for_click = host.window.clone();
                let id = register_action(ctx, move || invoke_standard_item(&win_for_click, kind));
                let _ = item.Click(&RoutedEventHandler::new(move |_, _| {
                    fire_action(id);
                    Ok(())
                }));
                if let Some(display_shortcut) = kind.default_shortcut() {
                    super::ignore_error(item.SetKeyboardAcceleratorTextOverride(&super::hstring(
                        display_shortcut.display_label(),
                    )));
                }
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
                if shortcut.is_some() {
                    let win_for_accel = host.window.clone();
                    attach_shortcut(
                        ctx,
                        host,
                        shortcut,
                        parent_enabled.clone(),
                        Rc::new(move || invoke_standard_item(&win_for_accel, kind)),
                    );
                }
                if let Ok(base) = item.cast::<MenuFlyoutItemBase>() {
                    out.push(base);
                }
            }
            MenuEntry::Dynamic(_) => {
                unreachable!("dynamic entries are handled by populate_flyout_items")
            }
        }
    }
    out
}

fn populate_flyout_items(
    ctx: &SetupContext,
    host: &Rc<WinUiWindowMenuHost>,
    items_vec: &IVector<MenuFlyoutItemBase>,
    parent_enabled: Rc<dyn Signal<Value = bool>>,
    entries: Vec<MenuEntry>,
) {
    let slots: Rc<RefCell<Vec<WinUiMenuSlot>>> = Rc::new(RefCell::new(Vec::new()));
    let mut dynamic_entries = Vec::new();

    for entry in entries {
        if matches!(entry, MenuEntry::Dynamic(_)) {
            let idx = slots.borrow().len();
            slots.borrow_mut().push(WinUiMenuSlot::Dynamic(0));
            dynamic_entries.push((idx, entry));
        } else {
            let built = build_flyout_entries(ctx, host, parent_enabled.clone(), vec![entry]);
            let count = built.len();
            for item in built {
                super::ignore_error(items_vec.Append(&item));
            }
            slots.borrow_mut().push(WinUiMenuSlot::Static(count));
        }
    }

    for (slot_index, entry) in dynamic_entries {
        let MenuEntry::Dynamic(section) = entry else {
            continue;
        };
        let parent_comp = ctx.component_id();
        let child_scope: Rc<RefCell<Option<ComponentId>>> = Rc::new(RefCell::new(None));
        let slots = slots.clone();
        let items_vec = items_vec.clone();
        let host = host.clone();
        let parent_enabled = parent_enabled.clone();
        let child_for_effect = child_scope.clone();
        ctx.create_effect(move |scope, _| {
            let next_entries = section.build_flat(true);
            if let Some(prev) = child_for_effect.borrow_mut().take() {
                scope.dispose_component(prev);
            }
            let start_offset: usize = {
                let mut slots_mut = slots.borrow_mut();
                let start = slots_mut[..slot_index].iter().map(WinUiMenuSlot::len).sum();
                if let WinUiMenuSlot::Dynamic(old_count) = &mut slots_mut[slot_index] {
                    for _ in 0..*old_count {
                        super::ignore_error(items_vec.RemoveAt(start as u32));
                    }
                    *old_count = 0;
                }
                start
            };

            let (comp_id, built) = scope.setup_child(parent_comp, |child_ctx| {
                build_flyout_entries(child_ctx, &host, parent_enabled.clone(), next_entries)
            });
            *child_for_effect.borrow_mut() = Some(comp_id);
            let new_count = built.len();
            for (i, item) in built.iter().enumerate() {
                super::ignore_error(items_vec.InsertAt((start_offset + i) as u32, item));
            }
            if let WinUiMenuSlot::Dynamic(count) = &mut slots.borrow_mut()[slot_index] {
                *count = new_count;
            }
            normalize_separator_visibility(&items_vec);
        });

        let scope_for_cleanup = ctx.scope();
        ctx.on_cleanup(move || {
            if let Some(prev) = child_scope.borrow_mut().take() {
                scope_for_cleanup.dispose_component(prev);
            }
        });
    }

    normalize_separator_visibility(items_vec);
}

fn transparent_brush() -> Option<SolidColorBrush> {
    let brush = SolidColorBrush::new().ok()?;
    brush
        .SetColor(windows::UI::Color {
            A: 0,
            R: 0,
            G: 0,
            B: 0,
        })
        .ok()?;
    Some(brush)
}

fn subtle_divider_brush() -> Option<SolidColorBrush> {
    let brush = SolidColorBrush::new().ok()?;
    brush
        .SetColor(windows::UI::Color {
            A: 36,
            R: 128,
            G: 128,
            B: 128,
        })
        .ok()?;
    Some(brush)
}

fn build_xaml_menu_bar(
    ctx: &SetupContext,
    host: &Rc<WinUiWindowMenuHost>,
    id: u64,
    spec: MenuBarSpec,
) -> Border {
    // Covered bars stay mounted. Check the current stack at dispatch time,
    // including the interval before the app fallback is rebuilt on the next tick.
    let weak_host = Rc::downgrade(host);
    crate::widgets::scope_shortcuts_active(ctx, move || {
        let Some(host) = weak_host.upgrade() else {
            return false;
        };
        if let Some(top) = host.stack.borrow().last() {
            return top.id == id;
        }
        APP_MENU_SPECS.with(|specs| specs.borrow().last().is_some_and(|(top, _)| *top == id))
    });
    let menus = resolve_standard_menu_bar(&spec);
    let container = Border::new().expect("failed to create WinUI menu bar Border");
    super::ignore_error(container.SetBorderThickness(Thickness {
        Left: 0.0,
        Top: 0.0,
        Right: 0.0,
        Bottom: 1.0,
    }));
    if let Some(border_brush) = subtle_divider_brush() {
        super::ignore_error(container.SetBorderBrush(&border_brush));
    }
    super::ignore_error(container.SetPadding(Thickness {
        Left: 6.0,
        Top: 2.0,
        Right: 6.0,
        Bottom: 2.0,
    }));

    let row = StackPanel::new().expect("failed to create WinUI menu bar StackPanel");
    super::ignore_error(row.SetOrientation(Orientation::Horizontal));
    super::ignore_error(row.SetSpacing(2.0));

    let clear_bg = transparent_brush();
    if let Ok(children) = row.Children() {
        for menu in menus {
            let button = XamlButton::new().expect("failed to create WinUI menu trigger Button");
            super::ignore_error(button.SetBorderThickness(Thickness {
                Left: 0.0,
                Top: 0.0,
                Right: 0.0,
                Bottom: 0.0,
            }));
            super::ignore_error(button.SetPadding(Thickness {
                Left: 10.0,
                Top: 5.0,
                Right: 10.0,
                Bottom: 5.0,
            }));
            if let Some(bg) = &clear_bg {
                super::ignore_error(button.SetBackground(bg));
            }

            let btn_for_title = button.clone();
            let title_sig = menu.title.clone();
            ctx.create_effect(move |_, _| {
                if let Ok(label) = PropertyValue::CreateString(&super::hstring(title_sig.read())) {
                    super::ignore_error(btn_for_title.SetContent(&label));
                }
            });

            let btn_for_enabled = button.clone();
            let enabled_sig = menu.enabled.clone();
            ctx.create_effect(move |_, _| {
                super::ignore_error(btn_for_enabled.SetIsEnabled(enabled_sig.read()));
            });

            let flyout = MenuFlyout::new().expect("failed to create MenuFlyout");
            super::ignore_error(flyout.SetPlacement(FlyoutPlacementMode::BottomEdgeAlignedLeft));
            if let Ok(items_vec) = flyout.Items() {
                populate_flyout_items(ctx, host, &items_vec, menu.enabled, menu.entries);
            }
            super::ignore_error(button.SetFlyout(&flyout));

            if let Ok(el) = button.cast::<UIElement>() {
                super::ignore_error(children.Append(&el));
            }
        }
    }

    if let Ok(el) = row.cast::<UIElement>() {
        super::ignore_error(container.SetChild(&el));
    }
    container
}

impl MenuBarPlatform for super::WinUI {
    fn mount_menu_bar(ctx: &mut SetupContext, menu_bar: MenuBar<Self>) {
        let spec = menu_bar.into_spec();
        let id = NEXT_MENU_BAR_ID.fetch_add(1, Ordering::Relaxed);

        if let Some(host) = ctx.use_context(&WINDOW_MENU_HOST).map(|s| s.read()) {
            let bar = build_xaml_menu_bar(ctx, &host, id, spec);
            host.push(id, bar);
            ctx.on_cleanup(move || {
                host.remove(id);
            });
            return;
        }

        // App-scoped MenuBar: store spec and bump revision so every open
        // WinUI window without a window-scoped override instantiates its own
        // native menu bar control.
        let app_rev = ctx.use_context(&APP_MENU_REVISION).map(|s| s.read());
        APP_MENU_SPECS.with(|specs| specs.borrow_mut().push((id, spec)));
        if let Some(rev) = &app_rev {
            rev.update(rev.read().wrapping_add(1));
        }

        ctx.on_cleanup(move || {
            APP_MENU_SPECS.with(|specs| {
                specs.borrow_mut().retain(|(entry_id, _)| *entry_id != id);
            });
            if let Some(rev) = &app_rev {
                rev.update(rev.read().wrapping_add(1));
            }
        });
    }
}

impl DesktopPlatform for super::WinUI {}
