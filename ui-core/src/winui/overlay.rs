use crate::widgets::{
    Alert, AlertAction, AlertActionRole, AlertPlatform, ContextMenu, ContextMenuPlatform,
    HostedView, NativeView, Sheet, SheetPlatform, ToastHost, ToastPlatform, bind_sheet,
    row_content,
};
use kale_core::{SetupContext, Signal, StoredSignal};
use naui_winui3::Microsoft::UI::Dispatching::{DispatcherQueue, DispatcherQueueTimer};
use naui_winui3::Microsoft::UI::Xaml::Controls::{
    Border, Button as XamlButton, ContentControl, ContentDialog, ContentDialogResult, MenuFlyout,
    MenuFlyoutItem, Orientation, Panel, ScrollViewer, StackPanel, TextBlock,
};
use naui_winui3::Microsoft::UI::Xaml::Media::SolidColorBrush;
use naui_winui3::Microsoft::UI::Xaml::{
    CornerRadius, ElementTheme, FrameworkElement, HorizontalAlignment, RoutedEventHandler,
    TextWrapping, Thickness, UIElement, VerticalAlignment, Visibility, XamlRoot,
};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use windows::Foundation::{PropertyValue, Rect, Size as WinSize, TimeSpan, TypedEventHandler};
use windows_core::Interface;
use windows_future::AsyncOperationCompletedHandler;

struct AlertDispatch {
    open: StoredSignal<bool>,
    active: Rc<RefCell<Option<(usize, ContentDialog)>>>,
    primary: Option<AlertAction>,
    secondary: Option<AlertAction>,
    cancel: Option<AlertAction>,
    chosen_overflow: Rc<RefCell<Option<AlertAction>>>,
    overflow_ids: Vec<usize>,
}

/// Completes a presentation only if `id` is still the active presentation.
/// Returns `true` when `id` matched and cleared `active`, or `false` when
/// another presentation has already replaced it (or it was already closed).
fn take_if_active<D>(active: &RefCell<Option<(usize, D)>>, id: usize) -> Option<D> {
    let mut slot = active.borrow_mut();
    if slot.as_ref().is_some_and(|(current, _)| *current == id) {
        slot.take().map(|(_, dialog)| dialog)
    } else {
        None
    }
}

/// Rolls back a failed presentation. When `started` is `true` (e.g. `ShowAsync`
/// succeeded but attaching the completion handler failed), `hide` is called on
/// the presented dialog before dropping its handle.
fn rollback_presentation<D>(
    active: &RefCell<Option<(usize, D)>>,
    id: usize,
    started: bool,
    hide: impl FnOnce(&D),
) {
    if let Some(dialog) = take_if_active(active, id)
        && started
    {
        hide(&dialog);
    }
}

thread_local! {
    static ALERTS: RefCell<HashMap<usize, AlertDispatch>> = RefCell::new(HashMap::new());
    static NEXT_ALERT: Cell<usize> = const { Cell::new(0) };
    static OVERFLOW_ACTIONS: RefCell<HashMap<usize, Rc<dyn Fn()>>> = RefCell::new(HashMap::new());
    static NEXT_OVERFLOW_ACTION: Cell<usize> = const { Cell::new(0) };
    static SHEETS: RefCell<HashMap<usize, (Rc<Cell<bool>>, Rc<dyn Fn()>)>> = RefCell::new(HashMap::new());
    static NEXT_SHEET: Cell<usize> = const { Cell::new(0) };
    static ACTIVE_SHEET_DIALOG: RefCell<Option<UIElement>> = const { RefCell::new(None) };
    static MENU_ACTIONS: RefCell<HashMap<usize, Rc<dyn Fn()>>> = RefCell::new(HashMap::new());
    static NEXT_MENU_ACTION: Cell<usize> = const { Cell::new(0) };
}

#[cfg(debug_assertions)]
pub(crate) fn active_sheet_element() -> Option<UIElement> {
    ACTIVE_SHEET_DIALOG.with(|slot| slot.borrow().clone())
}

fn clear_overflow_actions(ids: &[usize]) {
    if ids.is_empty() {
        return;
    }
    OVERFLOW_ACTIONS.with(|actions| {
        let mut actions = actions.borrow_mut();
        for id in ids {
            actions.remove(id);
        }
    });
}

fn xaml_root(ctx: &SetupContext) -> Option<XamlRoot> {
    ctx.use_context(&super::window::ROOT_ELEMENT)
        .and_then(|element| element.read().XamlRoot().ok())
}

impl AlertPlatform for super::WinUI {
    fn mount_alert(ctx: &mut SetupContext, alert: Alert<Self>) {
        let root_signal = ctx.use_context(&super::window::ROOT_ELEMENT);
        let requested_theme = ctx.use_context(&super::window::REQUESTED_THEME);
        let open = alert.open.clone();
        let actions = Rc::new(alert.resolved_actions());
        let title = alert.title;
        let message = alert.message;
        let active: Rc<RefCell<Option<(usize, ContentDialog)>>> = Rc::new(RefCell::new(None));

        ctx.on_cleanup({
            let active = active.clone();
            move || {
                if let Some((id, dialog)) = active.borrow_mut().take() {
                    if let Some(dispatch) = ALERTS.with(|alerts| alerts.borrow_mut().remove(&id)) {
                        clear_overflow_actions(&dispatch.overflow_ids);
                    }
                    super::ignore_error(dialog.Hide());
                }
            }
        });

        if let Some(theme_signal) = requested_theme.clone() {
            let active = active.clone();
            ctx.create_effect(move |_, _| {
                let theme = theme_signal.read();
                if let Some((_, dialog)) = active.borrow().as_ref() {
                    super::ignore_error(dialog.SetRequestedTheme(theme));
                }
            });
        }

        ctx.create_effect(move |_, _| {
            let should_open = open.read();
            let is_open = active.borrow().is_some();
            if should_open && !is_open {
                let Some(xaml_root) = root_signal
                    .as_ref()
                    .and_then(|el| el.read().XamlRoot().ok())
                else {
                    open.update_if_changes(false);
                    return;
                };
                let dialog = ContentDialog::new().expect("failed to create ContentDialog");
                super::ignore_error(dialog.SetXamlRoot(&xaml_root));
                if let Some(theme) = requested_theme.as_ref().map(Signal::read) {
                    super::ignore_error(dialog.SetRequestedTheme(theme));
                }
                if let Ok(title_obj) = PropertyValue::CreateString(&super::hstring(title.read())) {
                    super::ignore_error(dialog.SetTitle(&title_obj));
                }

                let mut primary: Option<AlertAction> = None;
                let mut secondary: Option<AlertAction> = None;
                let mut cancel: Option<AlertAction> = None;
                let mut overflow: Vec<AlertAction> = Vec::new();
                for action in actions.iter() {
                    if action.role == AlertActionRole::Cancel && cancel.is_none() {
                        super::ignore_error(
                            dialog.SetCloseButtonText(&super::hstring(&action.title)),
                        );
                        cancel = Some(action.clone());
                    } else if primary.is_none() {
                        super::ignore_error(
                            dialog.SetPrimaryButtonText(&super::hstring(&action.title)),
                        );
                        primary = Some(action.clone());
                    } else if secondary.is_none() {
                        super::ignore_error(
                            dialog.SetSecondaryButtonText(&super::hstring(&action.title)),
                        );
                        secondary = Some(action.clone());
                    } else {
                        // Never place a non-cancel action into CloseButtonText,
                        // because Escape also yields ContentDialogResult::None.
                        overflow.push(action.clone());
                    }
                }

                let chosen_overflow: Rc<RefCell<Option<AlertAction>>> = Rc::new(RefCell::new(None));
                let mut overflow_ids = Vec::new();
                let msg = message.read();
                if overflow.is_empty() {
                    if let Ok(msg_obj) = PropertyValue::CreateString(&super::hstring(&msg)) {
                        super::ignore_error(dialog.SetContent(&msg_obj));
                    }
                } else {
                    let panel = StackPanel::new().expect("failed to create alert StackPanel");
                    super::ignore_error(panel.SetOrientation(Orientation::Vertical));
                    super::ignore_error(panel.SetSpacing(8.0));
                    if let Ok(children) = panel.Children() {
                        if !msg.is_empty() {
                            let text = TextBlock::new().expect("failed to create alert TextBlock");
                            super::ignore_error(text.SetText(&super::hstring(&msg)));
                            super::ignore_error(text.SetTextWrapping(TextWrapping::Wrap));
                            super::ignore_error(children.Append(&super::to_element(&text)));
                        }
                        for action in overflow {
                            let button = XamlButton::new().expect("failed to create alert Button");
                            if let Ok(label) =
                                PropertyValue::CreateString(&super::hstring(&action.title))
                            {
                                super::ignore_error(button.SetContent(&label));
                            }
                            super::ignore_error(
                                button.SetHorizontalAlignment(HorizontalAlignment::Stretch),
                            );
                            let action_cb = action.clone();
                            let chosen_cb = chosen_overflow.clone();
                            let dialog_cb = dialog.clone();
                            let id = NEXT_OVERFLOW_ACTION.with(|next| next.replace(next.get() + 1));
                            OVERFLOW_ACTIONS.with(|map| {
                                map.borrow_mut().insert(
                                    id,
                                    Rc::new(move || {
                                        *chosen_cb.borrow_mut() = Some(action_cb.clone());
                                        super::ignore_error(dialog_cb.Hide());
                                    }),
                                );
                            });
                            overflow_ids.push(id);
                            let _ = button.Click(&RoutedEventHandler::new(move |_, _| {
                                if let Some(cb) =
                                    OVERFLOW_ACTIONS.with(|map| map.borrow().get(&id).cloned())
                                {
                                    cb();
                                }
                                Ok(())
                            }));
                            super::ignore_error(children.Append(&super::to_element(&button)));
                        }
                    }
                    super::ignore_error(dialog.SetContent(&panel));
                }

                let id = NEXT_ALERT.with(|next| next.replace(next.get() + 1));
                ALERTS.with(|alerts| {
                    alerts.borrow_mut().insert(
                        id,
                        AlertDispatch {
                            open: open.clone(),
                            active: active.clone(),
                            primary,
                            secondary,
                            cancel,
                            chosen_overflow,
                            overflow_ids: overflow_ids.clone(),
                        },
                    );
                });

                *active.borrow_mut() = Some((id, dialog.clone()));
                match dialog.ShowAsync() {
                    Ok(op) => {
                        if let Err(err) =
                            op.SetCompleted(&AsyncOperationCompletedHandler::new(move |op, _| {
                                if let Some(dispatch) =
                                    ALERTS.with(|alerts| alerts.borrow_mut().remove(&id))
                                {
                                    clear_overflow_actions(&dispatch.overflow_ids);
                                    if take_if_active(&dispatch.active, id).is_none() {
                                        return Ok(());
                                    }
                                    dispatch.open.update_if_changes(false);
                                    if let Some(action) =
                                        dispatch.chosen_overflow.borrow_mut().take()
                                    {
                                        (action.on_press)();
                                    } else if let Some(op) = op.as_ref()
                                        && let Ok(result) = op.GetResults()
                                    {
                                        let chosen = match result {
                                            ContentDialogResult::Primary => dispatch.primary,
                                            ContentDialogResult::Secondary => dispatch.secondary,
                                            _ => dispatch.cancel,
                                        };
                                        if let Some(action) = chosen {
                                            (action.on_press)();
                                        }
                                    }
                                }
                                Ok(())
                            }))
                        {
                            tracing::warn!(
                                ?err,
                                "WinUI ContentDialog SetCompleted failed; hiding dialog"
                            );
                            ALERTS.with(|alerts| alerts.borrow_mut().remove(&id));
                            clear_overflow_actions(&overflow_ids);
                            rollback_presentation(&active, id, true, |d| {
                                super::ignore_error(d.Hide());
                            });
                            open.update_if_changes(false);
                        }
                    }
                    Err(err) => {
                        tracing::warn!(?err, "WinUI ContentDialog ShowAsync failed");
                        ALERTS.with(|alerts| alerts.borrow_mut().remove(&id));
                        clear_overflow_actions(&overflow_ids);
                        rollback_presentation(&active, id, false, |_| {});
                        open.update_if_changes(false);
                    }
                }
            } else if !should_open && is_open {
                if let Some((id, dialog)) = active.borrow_mut().take() {
                    if let Some(dispatch) = ALERTS.with(|alerts| alerts.borrow_mut().remove(&id)) {
                        clear_overflow_actions(&dispatch.overflow_ids);
                    }
                    super::ignore_error(dialog.Hide());
                }
            }
        });
    }
}

struct WinUISheetHandle {
    dialog: ContentDialog,
    dismissed: Rc<Cell<bool>>,
    id: usize,
    panel_key: usize,
}

impl Drop for WinUISheetHandle {
    fn drop(&mut self) {
        ACTIVE_SHEET_DIALOG.with(|slot| {
            *slot.borrow_mut() = None;
        });
        super::panel::unregister_panel(self.panel_key);
    }
}

/// Hosts a sheet's root view inside a WinUI `ContentDialog`.
///
/// Mirrors Android's `KaleSheetContainer`: if the sheet contains a
/// flex-growing `ScrollViewer` (`flex_basis: 0`) that collapsed to 0 height
/// under `ContentDialog`'s auto-height measure pass, measures the scroll
/// content's natural height, clamps to the available dialog height, and
/// re-measures the sheet root at that exact height so the scroll area expands
/// naturally and scrolls when overflowing.
struct SheetPanel {
    child: UIElement,
}

fn collapsed_scroll_height(element: &UIElement, avail_w: f32, max_h: f32) -> f32 {
    if max_h <= 0.0 {
        return 0.0;
    }
    if let Ok(sv) = element.cast::<ScrollViewer>() {
        let desired_h = sv.DesiredSize().map(|s| s.Height).unwrap_or(0.0);
        if desired_h <= 0.5
            && let Ok(content) = sv.Content()
            && let Ok(inner) = content.cast::<UIElement>()
        {
            let sv_w = sv.DesiredSize().map(|s| s.Width).unwrap_or(0.0);
            let inner_w = if sv_w > 0.5 { sv_w } else { avail_w };
            super::ignore_error(inner.Measure(WinSize {
                Width: inner_w,
                Height: f32::INFINITY,
            }));
            return inner
                .DesiredSize()
                .map(|s| s.Height.min(max_h))
                .unwrap_or(0.0);
        }
        return 0.0;
    }
    if let Ok(panel) = element.cast::<Panel>()
        && let Ok(children) = panel.Children()
    {
        let mut total = 0.0_f32;
        let count = children.Size().unwrap_or(0);
        for i in 0..count {
            if let Ok(child) = children.GetAt(i) {
                total += collapsed_scroll_height(&child, avail_w, max_h);
                if total >= max_h {
                    return max_h;
                }
            }
        }
        return total;
    }
    if let Ok(border) = element.cast::<Border>()
        && let Ok(child) = border.Child()
    {
        return collapsed_scroll_height(&child, avail_w, max_h);
    }
    if let Ok(cc) = element.cast::<ContentControl>()
        && let Ok(content) = cc.Content()
        && let Ok(child) = content.cast::<UIElement>()
    {
        return collapsed_scroll_height(&child, avail_w, max_h);
    }
    0.0
}

impl super::panel::PanelLayout for SheetPanel {
    fn measure(&self, available: WinSize) -> WinSize {
        let avail_w = if available.Width.is_finite() {
            available.Width.max(0.0)
        } else {
            420.0
        };
        let max_h = if available.Height.is_finite() {
            available.Height.max(0.0)
        } else {
            520.0
        };
        if let Ok(fe) = self.child.cast::<FrameworkElement>() {
            super::ignore_error(fe.SetHeight(f64::NAN));
        }
        super::ignore_error(self.child.Measure(WinSize {
            Width: avail_w,
            Height: max_h,
        }));
        let desired = self.child.DesiredSize().unwrap_or_default();
        let extra = collapsed_scroll_height(&self.child, avail_w, max_h);
        if extra > 0.5 {
            let target_h = (desired.Height + extra).min(max_h);
            if let Ok(fe) = self.child.cast::<FrameworkElement>() {
                super::ignore_error(fe.SetHeight(f64::from(target_h)));
            }
            super::ignore_error(self.child.Measure(WinSize {
                Width: avail_w,
                Height: target_h,
            }));
            let expanded = self.child.DesiredSize().unwrap_or_default();
            return WinSize {
                Width: expanded.Width.min(avail_w),
                Height: target_h,
            };
        }
        WinSize {
            Width: desired.Width.min(avail_w),
            Height: desired.Height.min(max_h),
        }
    }

    fn arrange(&self, final_size: WinSize) -> WinSize {
        super::ignore_error(self.child.Arrange(Rect {
            X: 0.0,
            Y: 0.0,
            Width: final_size.Width.max(0.0),
            Height: final_size.Height.max(0.0),
        }));
        final_size
    }
}

impl SheetPlatform for super::WinUI {
    fn mount_sheet(ctx: &mut SetupContext, sheet: Sheet<Self>) {
        let root = xaml_root(ctx);
        let root_signal = ctx.use_context(&super::window::ROOT_ELEMENT);
        let requested_theme = ctx.use_context(&super::window::REQUESTED_THEME);
        let active_dialog: Rc<RefCell<Option<ContentDialog>>> = Rc::new(RefCell::new(None));
        if let Some(theme_signal) = requested_theme.clone() {
            let active_dialog = active_dialog.clone();
            ctx.create_effect(move |_, _| {
                let theme = theme_signal.read();
                if let Some(dialog) = active_dialog.borrow().as_ref() {
                    super::ignore_error(dialog.SetRequestedTheme(theme));
                }
            });
        }
        let active_for_open = active_dialog.clone();
        let active_for_close = active_dialog;
        bind_sheet(
            ctx,
            sheet,
            move |view, on_native_dismiss| {
                let dialog = ContentDialog::new().expect("failed to create sheet ContentDialog");
                let xaml_root = root.clone().or_else(|| {
                    root_signal
                        .as_ref()
                        .and_then(|el| el.read().XamlRoot().ok())
                });
                if let Some(xaml_root) = xaml_root {
                    super::ignore_error(dialog.SetXamlRoot(&xaml_root));
                }
                let theme = requested_theme
                    .as_ref()
                    .map(Signal::read)
                    .unwrap_or(ElementTheme::Default);
                super::ignore_error(dialog.SetRequestedTheme(theme));
                *active_for_open.borrow_mut() = Some(dialog.clone());
                let layout = Rc::new(SheetPanel {
                    child: view.clone(),
                });
                let (container, panel_key) = super::panel::create_owned_panel(layout);
                if let Ok(children) = container.Children() {
                    super::ignore_error(children.Append(&view));
                }
                super::ignore_error(dialog.SetContent(&container));
                super::ignore_error(dialog.SetCloseButtonText(&super::hstring("Close")));
                ACTIVE_SHEET_DIALOG.with(|slot| {
                    *slot.borrow_mut() = dialog.cast::<UIElement>().ok();
                });
                let dismissed = Rc::new(Cell::new(false));
                let id = NEXT_SHEET.with(|next| next.replace(next.get() + 1));
                SHEETS.with(|sheets| {
                    sheets
                        .borrow_mut()
                        .insert(id, (dismissed.clone(), on_native_dismiss.clone()));
                });
                match dialog.ShowAsync() {
                    Ok(op) => {
                        if let Err(err) =
                            op.SetCompleted(&AsyncOperationCompletedHandler::new(move |_, _| {
                                if let Some((dismissed, on_dismiss)) =
                                    SHEETS.with(|sheets| sheets.borrow_mut().remove(&id))
                                    && !dismissed.replace(true)
                                {
                                    on_dismiss();
                                }
                                Ok(())
                            }))
                        {
                            tracing::warn!(?err, "WinUI sheet SetCompleted failed; hiding dialog");
                            SHEETS.with(|sheets| sheets.borrow_mut().remove(&id));
                            super::ignore_error(dialog.Hide());
                            if !dismissed.replace(true) {
                                on_native_dismiss();
                            }
                        }
                    }
                    Err(err) => {
                        tracing::warn!(?err, "WinUI sheet ShowAsync failed");
                        SHEETS.with(|sheets| sheets.borrow_mut().remove(&id));
                        if !dismissed.replace(true) {
                            on_native_dismiss();
                        }
                    }
                }
                WinUISheetHandle {
                    dialog,
                    dismissed,
                    id,
                    panel_key,
                }
            },
            move |handle| {
                let _ = active_for_close.borrow_mut().take();
                handle.dismissed.set(true);
                SHEETS.with(|sheets| sheets.borrow_mut().remove(&handle.id));
                super::ignore_error(handle.dialog.Hide());
            },
        );
    }
}

impl ContextMenuPlatform for super::WinUI {
    fn mount_context_menu(ctx: &mut SetupContext, menu: ContextMenu<Self>) {
        let modifier = menu.view_modifier();
        let items = menu.items;
        let child = menu.child;
        NativeView::from_parts(
            move |ctx| {
                let host = HostedView::new(
                    &ctx.scope(),
                    ctx.component_id(),
                    &super::VIEW_REGISTRY_KEY,
                    |ctx| {
                        ctx.boxed_child(row_content::<super::flex::Flex>(child));
                    },
                );
                let view = host
                    .view()
                    .expect("context menu Flex must register a root view");
                let flyout = MenuFlyout::new().expect("failed to create MenuFlyout");
                let mut registered_ids = Vec::new();
                if let Ok(flyout_items) = flyout.Items() {
                    for item in items {
                        let menu_item =
                            MenuFlyoutItem::new().expect("failed to create MenuFlyoutItem");
                        super::ignore_error(menu_item.SetText(&super::hstring(&item.title)));
                        let id = NEXT_MENU_ACTION.with(|next| next.replace(next.get() + 1));
                        MENU_ACTIONS
                            .with(|actions| actions.borrow_mut().insert(id, item.on_press));
                        registered_ids.push(id);
                        let _ = menu_item.Click(&RoutedEventHandler::new(move |_, _| {
                            if let Some(cb) =
                                MENU_ACTIONS.with(|actions| actions.borrow().get(&id).cloned())
                            {
                                cb();
                            }
                            Ok(())
                        }));
                        if let Ok(base) = menu_item
                            .cast::<naui_winui3::Microsoft::UI::Xaml::Controls::MenuFlyoutItemBase>()
                        {
                            super::ignore_error(flyout_items.Append(&base));
                        }
                    }
                }
                super::ignore_error(view.SetContextFlyout(&flyout));
                ctx.on_cleanup({
                    let view = view.clone();
                    move || {
                        super::ignore_error(view.SetContextFlyout(None));
                        MENU_ACTIONS.with(|actions| {
                            let mut actions = actions.borrow_mut();
                            for id in registered_ids {
                                actions.remove(&id);
                            }
                        });
                        drop(host);
                    }
                });
                view
            },
            |view| view,
            |_, _| {},
            modifier,
            &super::VIEW_REGISTRY_KEY,
        )
        .setup_in_component(ctx);
    }
}

thread_local! {
    static TOAST_CALLBACKS: RefCell<HashMap<usize, Rc<dyn Fn()>>> = RefCell::new(HashMap::new());
    static NEXT_TOAST_CALLBACK: Cell<usize> = const { Cell::new(0) };
}

/// WinRT handlers must be `Send`, so they carry only an id into this
/// UI-thread table.
fn register_toast_callback(callback: impl Fn() + 'static) -> usize {
    let id = NEXT_TOAST_CALLBACK.with(|next| next.replace(next.get() + 1));
    TOAST_CALLBACKS.with(|map| map.borrow_mut().insert(id, Rc::new(callback)));
    id
}

fn fire_toast_callback(id: usize) {
    let callback = TOAST_CALLBACKS.with(|map| map.borrow().get(&id).cloned());
    if let Some(callback) = callback {
        callback();
    }
}

struct WinUIToastHandle {
    overlay: Border,
    timer: DispatcherQueueTimer,
    callbacks: Vec<usize>,
}

impl WinUIToastHandle {
    fn dismiss(self) {
        TOAST_CALLBACKS.with(|map| {
            let mut map = map.borrow_mut();
            for id in &self.callbacks {
                map.remove(id);
            }
        });
        super::ignore_error(self.timer.Stop());
        super::ignore_error(self.overlay.SetVisibility(Visibility::Collapsed));
        super::ignore_error(self.overlay.SetChild(None::<&UIElement>));
    }
}

fn toast_color(a: u8, r: u8, g: u8, b: u8) -> windows::UI::Color {
    windows::UI::Color {
        A: a,
        R: r,
        G: g,
        B: b,
    }
}

fn solid_brush(color: windows::UI::Color) -> Option<SolidColorBrush> {
    let brush = SolidColorBrush::new().ok()?;
    brush.SetColor(color).ok()?;
    Some(brush)
}

impl ToastPlatform for super::WinUI {
    fn mount_toast_host(ctx: &mut SetupContext, host: ToastHost<Self>) {
        let controller = host.controller().clone();
        let current = controller.current();
        let Some(overlay) = ctx
            .use_context(&super::window::TOAST_OVERLAY)
            .map(|s| s.read())
        else {
            return;
        };
        let active: Rc<RefCell<Option<WinUIToastHandle>>> = Rc::new(RefCell::new(None));

        ctx.on_cleanup({
            let active = active.clone();
            move || {
                if let Some(handle) = active.borrow_mut().take() {
                    handle.dismiss();
                }
            }
        });

        ctx.create_effect(move |_, _| {
            if let Some(prev) = active.borrow_mut().take() {
                prev.dismiss();
            }
            let Some(item) = current.read() else {
                return;
            };
            let toast_id = item.id;
            let has_action = item.toast.action.is_some();
            let mut callbacks = Vec::new();

            if let Some(bg) = solid_brush(toast_color(240, 31, 31, 31)) {
                super::ignore_error(overlay.SetBackground(&bg));
            }
            super::ignore_error(overlay.SetCornerRadius(CornerRadius {
                TopLeft: 8.0,
                TopRight: 8.0,
                BottomRight: 8.0,
                BottomLeft: 8.0,
            }));
            super::ignore_error(overlay.SetPadding(Thickness {
                Left: 16.0,
                Top: 8.0,
                Right: if has_action { 8.0 } else { 16.0 },
                Bottom: 8.0,
            }));

            let Ok(row) = StackPanel::new() else {
                return;
            };
            super::ignore_error(row.SetOrientation(Orientation::Horizontal));
            super::ignore_error(row.SetSpacing(12.0));
            let Ok(children) = row.Children() else {
                return;
            };

            if let Ok(label) = TextBlock::new() {
                super::ignore_error(label.SetText(&item.toast.message.as_str().into()));
                super::ignore_error(label.SetVerticalAlignment(VerticalAlignment::Center));
                super::ignore_error(label.SetTextWrapping(TextWrapping::Wrap));
                if let Some(fg) = solid_brush(toast_color(255, 255, 255, 255)) {
                    super::ignore_error(label.SetForeground(&fg));
                }
                if let Ok(el) = label.cast::<UIElement>() {
                    super::ignore_error(children.Append(&el));
                }
            }

            if let Some(action) = item.toast.action
                && let Ok(btn) = XamlButton::new()
            {
                if let Ok(content) = PropertyValue::CreateString(&action.label.as_str().into()) {
                    super::ignore_error(btn.SetContent(&content));
                }
                super::ignore_error(btn.SetVerticalAlignment(VerticalAlignment::Center));
                let controller_cb = controller.clone();
                let action_id = register_toast_callback(move || {
                    controller_cb.trigger_action(toast_id);
                });
                callbacks.push(action_id);
                let _ = btn.Click(&RoutedEventHandler::new(move |_, _| {
                    fire_toast_callback(action_id);
                    Ok(())
                }));
                if let Ok(el) = btn.cast::<UIElement>() {
                    super::ignore_error(children.Append(&el));
                }
            }

            if let Ok(row_el) = row.cast::<UIElement>() {
                super::ignore_error(overlay.SetChild(&row_el));
            }
            super::ignore_error(overlay.SetVisibility(Visibility::Visible));

            let Ok(queue) = DispatcherQueue::GetForCurrentThread() else {
                return;
            };
            let Ok(timer) = queue.CreateTimer() else {
                return;
            };
            let ticks = (item.toast.duration.as_duration().as_nanos() / 100) as i64;
            super::ignore_error(timer.SetInterval(TimeSpan {
                Duration: ticks.max(500_000),
            }));
            super::ignore_error(timer.SetIsRepeating(false));
            let controller_timer = controller.clone();
            let timer_id = register_toast_callback(move || {
                controller_timer.complete(toast_id);
            });
            callbacks.push(timer_id);
            let _ = timer.Tick(&TypedEventHandler::<
                DispatcherQueueTimer,
                windows_core::IInspectable,
            >::new(move |_, _| {
                fire_toast_callback(timer_id);
                Ok(())
            }));
            super::ignore_error(timer.Start());

            *active.borrow_mut() = Some(WinUIToastHandle {
                overlay: overlay.clone(),
                timer,
                callbacks,
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rollback_hides_dialog_only_when_presentation_started() {
        let active: RefCell<Option<(usize, &'static str)>> = RefCell::new(Some((1, "A")));
        let mut hidden = Vec::new();
        rollback_presentation(&active, 1, false, |d| hidden.push(*d));
        assert!(active.borrow().is_none());
        assert!(hidden.is_empty());

        *active.borrow_mut() = Some((2, "B"));
        rollback_presentation(&active, 2, true, |d| hidden.push(*d));
        assert!(active.borrow().is_none());
        assert_eq!(hidden, vec!["B"]);
    }

    #[test]
    fn delayed_completion_of_closed_dialog_does_not_clear_reopened_dialog() {
        let active: RefCell<Option<(usize, &'static str)>> = RefCell::new(Some((1, "A")));
        // Programmatically close A and reopen B before A's completion fires.
        assert_eq!(take_if_active(&active, 1), Some("A"));
        *active.borrow_mut() = Some((2, "B"));

        // Delayed completion for A arrives: must NOT clear B.
        assert_eq!(take_if_active(&active, 1), None);
        assert_eq!(*active.borrow(), Some((2, "B")));

        // Completion for B arrives: clears B.
        assert_eq!(take_if_active(&active, 2), Some("B"));
        assert!(active.borrow().is_none());
    }
}
