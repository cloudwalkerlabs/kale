use super::label::color_brush;
use crate::widgets::{
    Color, DrawerPlatform, LAYOUT_DIRECTION, LayoutDirection, NativeView, NavigationDrawer,
    mount_drawer_panes,
};
use naui_winui3::Microsoft::UI::Xaml::Automation::{
    AutomationProperties, IAutomationPropertiesStatics,
};
use naui_winui3::Microsoft::UI::Xaml::Controls::{Border, Button, ContentControl, Control, Grid};
use naui_winui3::Microsoft::UI::Xaml::Input::KeyEventHandler;
use naui_winui3::Microsoft::UI::Xaml::Media::VisualTreeHelper;
use naui_winui3::Microsoft::UI::Xaml::{
    CornerRadius, DependencyObject, DependencyProperty, FlowDirection, FocusState,
    HorizontalAlignment, RoutedEventHandler, SizeChangedEventHandler, Thickness, VerticalAlignment,
    Visibility,
};
use reactive_core::{SetupContext, Signal, StoredSignal};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use windows::Foundation::EventHandler;
use windows::System::VirtualKey;
use windows_core::{HRESULT, IInspectable, Interface};

const MIN_SCRIM_WIDTH: f64 = 56.0;
const ACCESSIBILITY_VIEW_RAW: i32 = 0;

/// Calls `IAutomationPropertiesStatics::GetAccessibilityView` via its COM
/// vtable slot right after `AccessibilityViewProperty` (the slot is private in
/// `naui-winui3 0.20.1`).
fn get_accessibility_view(dep: &DependencyObject) -> windows_core::Result<i32> {
    let statics = windows_core::factory::<AutomationProperties, IAutomationPropertiesStatics>()?;
    let vtable = Interface::vtable(&statics);
    let raw_fn: usize = unsafe {
        let base = (&vtable.AccessibilityViewProperty as *const _) as *const usize;
        *base.add(1)
    };
    let func: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut i32) -> HRESULT =
        unsafe { std::mem::transmute(raw_fn) };
    let mut out = 0i32;
    unsafe { func(statics.as_raw(), dep.as_raw(), &mut out) }.ok()?;
    Ok(out)
}

/// Calls `IAutomationPropertiesStatics::SetAccessibilityView` via its COM
/// vtable slot right after `GetAccessibilityView` (`0 = Raw`, `1 = Control`,
/// `2 = Content`).
fn set_accessibility_view(dep: &DependencyObject, view: i32) -> windows_core::Result<()> {
    let statics = windows_core::factory::<AutomationProperties, IAutomationPropertiesStatics>()?;
    let vtable = Interface::vtable(&statics);
    let raw_fn: usize = unsafe {
        let base = (&vtable.AccessibilityViewProperty as *const _) as *const usize;
        *base.add(2)
    };
    let func: unsafe extern "system" fn(*mut c_void, *mut c_void, i32) -> HRESULT =
        unsafe { std::mem::transmute(raw_fn) };
    unsafe { func(statics.as_raw(), dep.as_raw(), view) }.ok()
}

type IsolatedUiaMap = HashMap<usize, (DependencyObject, Option<i32>)>;

/// Incrementally captures previous `AccessibilityView` state for any visual
/// descendant not yet tracked, records every currently live identity in `seen`,
/// and sets `AccessibilityView::Raw` so UI Automation Control and Content views
/// cannot traverse either initial or newly-mounted background nodes while the
/// drawer is open.
fn isolate_uia_subtree_incremental(
    root: &DependencyObject,
    prop: &DependencyProperty,
    unset: Option<&IInspectable>,
    saved: &mut IsolatedUiaMap,
    seen: &mut HashSet<usize>,
) {
    let key = super::com_identity(root);
    seen.insert(key);
    if !saved.contains_key(&key) {
        let local = root.ReadLocalValue(prop).ok();
        let prev = if local.is_some() && local.as_ref() != unset {
            get_accessibility_view(root).ok()
        } else {
            None
        };
        if set_accessibility_view(root, ACCESSIBILITY_VIEW_RAW).is_ok() {
            saved.insert(key, (root.clone(), prev));
        }
    }
    let count = VisualTreeHelper::GetChildrenCount(root).unwrap_or(0);
    for i in 0..count {
        if let Ok(child) = VisualTreeHelper::GetChild(root, i) {
            isolate_uia_subtree_incremental(&child, prop, unset, saved, seen);
        }
    }
}

fn restore_uia_entry(dep: &DependencyObject, prev: Option<i32>, prop: Option<&DependencyProperty>) {
    match prev {
        Some(view) => {
            let _ = set_accessibility_view(dep, view);
        }
        None => {
            if let Some(prop) = prop {
                let _ = dep.ClearValue(prop);
            }
        }
    }
}

fn restore_uia_subtree(saved: &mut IsolatedUiaMap) {
    let prop = AutomationProperties::AccessibilityViewProperty().ok();
    for (_, (dep, prev)) in saved.drain() {
        restore_uia_entry(&dep, prev, prop.as_ref());
    }
}

struct DrawerState {
    open: StoredSignal<bool>,
    grid: Grid,
    content_shell: ContentControl,
    pane: Border,
    drawer_view: super::NativeViewHandle,
    scrim: Button,
    preferred_width: f64,
    isolated_uia: Rc<RefCell<IsolatedUiaMap>>,
}

thread_local! {
    static DRAWERS: RefCell<HashMap<usize, DrawerState>> = RefCell::new(HashMap::new());
}
static NEXT_ID: AtomicUsize = AtomicUsize::new(0);

fn clamped_drawer_width(preferred: f64, host_width: f64) -> f64 {
    if host_width > 0.0 && host_width.is_finite() {
        let max_w = (host_width - MIN_SCRIM_WIDTH).max(1.0);
        preferred.min(max_w)
    } else {
        preferred
    }
}

fn find_focused_control(obj: &DependencyObject) -> Option<Control> {
    if let Ok(control) = obj.cast::<Control>()
        && control.FocusState().unwrap_or(FocusState::Unfocused) != FocusState::Unfocused
    {
        return Some(control);
    }
    let count = VisualTreeHelper::GetChildrenCount(obj).unwrap_or(0);
    for i in 0..count {
        if let Ok(child) = VisualTreeHelper::GetChild(obj, i)
            && let Some(found) = find_focused_control(&child)
        {
            return Some(found);
        }
    }
    None
}

fn find_first_focusable_control(obj: &DependencyObject) -> Option<Control> {
    if let Ok(control) = obj.cast::<Control>()
        && control.IsEnabled().unwrap_or(false)
        && control.IsTabStop().unwrap_or(false)
    {
        return Some(control);
    }
    let count = VisualTreeHelper::GetChildrenCount(obj).unwrap_or(0);
    for i in 0..count {
        if let Ok(child) = VisualTreeHelper::GetChild(obj, i)
            && let Some(found) = find_first_focusable_control(&child)
        {
            return Some(found);
        }
    }
    None
}

fn focus_drawer_or_scrim(drawer_view: &super::NativeViewHandle, scrim: &Button) {
    let moved = drawer_view
        .cast::<DependencyObject>()
        .ok()
        .and_then(|dep| find_first_focusable_control(&dep))
        .and_then(|ctrl| ctrl.Focus(FocusState::Programmatic).ok())
        .unwrap_or(false);
    if !moved {
        let _ = scrim.Focus(FocusState::Programmatic);
    }
}

fn apply_uia_isolation(content_shell: &ContentControl, isolated_uia: &RefCell<IsolatedUiaMap>) {
    let mut saved = isolated_uia.borrow_mut();
    if let (Ok(dep), Ok(prop)) = (
        content_shell.cast::<DependencyObject>(),
        AutomationProperties::AccessibilityViewProperty(),
    ) {
        let unset = DependencyProperty::UnsetValue().ok();
        let mut seen = HashSet::new();
        isolate_uia_subtree_incremental(&dep, &prop, unset.as_ref(), &mut saved, &mut seen);
        // Restore and release any elements that were detached or reparented
        // out of the background subtree so storage stays bounded by live nodes.
        saved.retain(|key, (detached, prev)| {
            if seen.contains(key) {
                true
            } else {
                restore_uia_entry(detached, *prev, Some(&prop));
                false
            }
        });
    }
}

impl DrawerPlatform for super::WinUI {
    fn mount_drawer(ctx: &mut SetupContext, drawer: NavigationDrawer<Self>) {
        let modifier = drawer.view_modifier();
        let open = drawer.open;
        let drawer_width = drawer.drawer_width as f64;
        let content = drawer.content;
        let drawer_content = drawer.drawer;
        let layout_dir = ctx.use_context(&LAYOUT_DIRECTION);

        NativeView::from_parts(
            move |ctx| {
                let (content_host, drawer_host) =
                    mount_drawer_panes::<Self>(ctx, content, drawer_content);
                let content_view = content_host
                    .view()
                    .expect("drawer content Flex must register a root view");
                let drawer_view = drawer_host
                    .view()
                    .expect("drawer pane Flex must register a root view");

                let grid = Grid::new().expect("failed to create WinUI drawer Grid");

                // Wrap content in a ContentControl so disabling it while the
                // modal drawer is open blocks keyboard/pointer interaction
                // across the entire background subtree without overwriting any
                // child's own reactive IsEnabled binding.
                let content_shell =
                    ContentControl::new().expect("failed to create WinUI drawer content host");
                super::ignore_error(
                    content_shell.SetHorizontalAlignment(HorizontalAlignment::Stretch),
                );
                super::ignore_error(content_shell.SetVerticalAlignment(VerticalAlignment::Stretch));
                super::ignore_error(
                    content_shell.SetHorizontalContentAlignment(HorizontalAlignment::Stretch),
                );
                super::ignore_error(
                    content_shell.SetVerticalContentAlignment(VerticalAlignment::Stretch),
                );
                super::ignore_error(content_shell.SetIsTabStop(false));
                super::ignore_error(content_shell.SetContent(&content_view));

                let scrim = Button::new().expect("failed to create WinUI drawer scrim");
                super::ignore_error(scrim.SetHorizontalAlignment(HorizontalAlignment::Stretch));
                super::ignore_error(scrim.SetVerticalAlignment(VerticalAlignment::Stretch));
                super::ignore_error(scrim.SetPadding(Thickness {
                    Left: 0.0,
                    Top: 0.0,
                    Right: 0.0,
                    Bottom: 0.0,
                }));
                super::ignore_error(scrim.SetBorderThickness(Thickness {
                    Left: 0.0,
                    Top: 0.0,
                    Right: 0.0,
                    Bottom: 0.0,
                }));
                super::ignore_error(scrim.SetCornerRadius(CornerRadius {
                    TopLeft: 0.0,
                    TopRight: 0.0,
                    BottomRight: 0.0,
                    BottomLeft: 0.0,
                }));
                if let Ok(brush) = color_brush(Color::rgba(0.0, 0.0, 0.0, 0.36)) {
                    super::ignore_error(scrim.SetBackground(&brush));
                }
                super::ignore_error(AutomationProperties::SetName(
                    &scrim,
                    &super::hstring("Dismiss navigation drawer"),
                ));
                super::ignore_error(scrim.SetVisibility(Visibility::Collapsed));

                let pane = Border::new().expect("failed to create WinUI drawer pane");
                super::ignore_error(pane.SetWidth(drawer_width));
                super::ignore_error(pane.SetHorizontalAlignment(HorizontalAlignment::Left));
                super::ignore_error(pane.SetVerticalAlignment(VerticalAlignment::Stretch));
                super::ignore_error(AutomationProperties::SetIsDialog(&pane, true));
                super::ignore_error(pane.SetChild(&drawer_view));
                super::ignore_error(pane.SetVisibility(Visibility::Collapsed));

                if let Ok(children) = grid.Children() {
                    super::ignore_error(children.Append(&super::to_element(&content_shell)));
                    super::ignore_error(children.Append(&super::to_element(&scrim)));
                    super::ignore_error(children.Append(&super::to_element(&pane)));
                }

                if let Some(dir) = layout_dir {
                    let grid_dir = grid.clone();
                    ctx.create_effect(move |_, _| {
                        let flow = if dir.read() == LayoutDirection::Rtl {
                            FlowDirection::RightToLeft
                        } else {
                            FlowDirection::LeftToRight
                        };
                        super::ignore_error(grid_dir.SetFlowDirection(flow));
                    });
                }

                let isolated_uia: Rc<RefCell<IsolatedUiaMap>> =
                    Rc::new(RefCell::new(HashMap::new()));
                let layout_token: Rc<RefCell<Option<i64>>> = Rc::new(RefCell::new(None));
                let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
                DRAWERS.with(|drawers| {
                    drawers.borrow_mut().insert(
                        id,
                        DrawerState {
                            open: open.clone(),
                            grid: grid.clone(),
                            content_shell: content_shell.clone(),
                            pane: pane.clone(),
                            drawer_view: drawer_view.clone(),
                            scrim: scrim.clone(),
                            preferred_width: drawer_width,
                            isolated_uia: isolated_uia.clone(),
                        },
                    );
                });

                // When a drawer mounts initially open, the effect runs before
                // the Grid enters the visual tree. Re-apply width clamping,
                // UIA subtree isolation, and initial drawer focus on Loaded.
                let loaded_token = grid.Loaded(&RoutedEventHandler::new(move |_, _| {
                    DRAWERS.with(|drawers| {
                        if let Some(state) = drawers.borrow().get(&id)
                            && state.open.read()
                        {
                            if let Ok(actual_w) = state.grid.ActualWidth() {
                                let clamped = clamped_drawer_width(state.preferred_width, actual_w);
                                super::ignore_error(state.pane.SetWidth(clamped));
                            }
                            apply_uia_isolation(&state.content_shell, &state.isolated_uia);
                            focus_drawer_or_scrim(&state.drawer_view, &state.scrim);
                        }
                    });
                    Ok(())
                }));

                // Clamp drawer width against actual host width on resize so a
                // narrow host always keeps a tappable scrim visible.
                let size_token = grid.SizeChanged(&SizeChangedEventHandler::new(move |_, args| {
                    if let Some(args) = args.as_ref()
                        && let Ok(new_size) = args.NewSize()
                    {
                        DRAWERS.with(|drawers| {
                            if let Some(state) = drawers.borrow().get(&id) {
                                let clamped = clamped_drawer_width(
                                    state.preferred_width,
                                    f64::from(new_size.Width),
                                );
                                super::ignore_error(state.pane.SetWidth(clamped));
                            }
                        });
                    }
                    Ok(())
                }));

                let scrim_token = scrim.Click(&RoutedEventHandler::new(move |_, _| {
                    DRAWERS.with(|drawers| {
                        if let Some(state) = drawers.borrow().get(&id) {
                            state.open.update_if_changes(false);
                        }
                    });
                    Ok(())
                }));

                let key_token = grid.PreviewKeyDown(&KeyEventHandler::new(move |_, args| {
                    if let Some(args) = args.as_ref()
                        && args.Key().is_ok_and(|key| key == VirtualKey::Escape)
                    {
                        let closed = DRAWERS.with(|drawers| {
                            if let Some(state) = drawers.borrow().get(&id)
                                && state.open.read()
                            {
                                state.open.update_if_changes(false);
                                true
                            } else {
                                false
                            }
                        });
                        if closed {
                            let _ = args.SetHandled(true);
                        }
                    }
                    Ok(())
                }));

                let was_open = Rc::new(Cell::new(false));
                let previous_focus: Rc<RefCell<Option<Control>>> = Rc::new(RefCell::new(None));
                {
                    let grid_eff = grid.clone();
                    let content_shell_eff = content_shell.clone();
                    let content_view_eff = content_view.clone();
                    let scrim_eff = scrim.clone();
                    let pane_eff = pane.clone();
                    let drawer_view_eff = drawer_view.clone();
                    let open_eff = open.clone();
                    let was_open = was_open.clone();
                    let previous_focus = previous_focus.clone();
                    let isolated_uia_eff = isolated_uia.clone();
                    let layout_token_eff = layout_token.clone();
                    ctx.create_effect(move |_, _| {
                        let is_open = open_eff.read();
                        if was_open.replace(is_open) == is_open {
                            return;
                        }
                        if is_open {
                            if let Ok(actual_w) = grid_eff.ActualWidth() {
                                let clamped = clamped_drawer_width(drawer_width, actual_w);
                                super::ignore_error(pane_eff.SetWidth(clamped));
                            }
                            if let Ok(dep) = content_view_eff.cast::<DependencyObject>() {
                                *previous_focus.borrow_mut() = find_focused_control(&dep);
                            }
                            super::ignore_error(scrim_eff.SetVisibility(Visibility::Visible));
                            super::ignore_error(pane_eff.SetVisibility(Visibility::Visible));
                            super::ignore_error(content_shell_eff.SetIsHitTestVisible(false));
                            super::ignore_error(content_shell_eff.SetIsEnabled(false));
                            apply_uia_isolation(&content_shell_eff, &isolated_uia_eff);
                            // Keep UIA isolation up to date if a reactive branch or
                            // virtualized list realizes new background descendants while
                            // the drawer stays open.
                            if layout_token_eff.borrow().is_none()
                                && let Ok(token) =
                                    content_shell_eff.LayoutUpdated(
                                        &EventHandler::<IInspectable>::new(move |_, _| {
                                            DRAWERS.with(|drawers| {
                                                if let Some(state) = drawers.borrow().get(&id)
                                                    && state.open.read()
                                                {
                                                    apply_uia_isolation(
                                                        &state.content_shell,
                                                        &state.isolated_uia,
                                                    );
                                                }
                                            });
                                            Ok(())
                                        }),
                                    )
                            {
                                *layout_token_eff.borrow_mut() = Some(token);
                            }
                            focus_drawer_or_scrim(&drawer_view_eff, &scrim_eff);
                        } else {
                            if let Some(token) = layout_token_eff.borrow_mut().take() {
                                super::ignore_error(content_shell_eff.RemoveLayoutUpdated(token));
                            }
                            super::ignore_error(scrim_eff.SetVisibility(Visibility::Collapsed));
                            super::ignore_error(pane_eff.SetVisibility(Visibility::Collapsed));
                            super::ignore_error(content_shell_eff.SetIsHitTestVisible(true));
                            super::ignore_error(content_shell_eff.SetIsEnabled(true));
                            restore_uia_subtree(&mut isolated_uia_eff.borrow_mut());
                            if let Some(prev) = previous_focus.borrow_mut().take()
                                && prev.IsLoaded().unwrap_or(false)
                            {
                                let _ = prev.Focus(FocusState::Programmatic);
                            }
                        }
                    });
                }

                {
                    let grid_cleanup = grid.clone();
                    let scrim_cleanup = scrim.clone();
                    let content_shell_cleanup = content_shell.clone();
                    ctx.on_cleanup(move || {
                        if let Some(token) = layout_token.borrow_mut().take() {
                            super::ignore_error(content_shell_cleanup.RemoveLayoutUpdated(token));
                        }
                        if let Ok(token) = loaded_token {
                            super::ignore_error(grid_cleanup.RemoveLoaded(token));
                        }
                        if let Ok(token) = size_token {
                            super::ignore_error(grid_cleanup.RemoveSizeChanged(token));
                        }
                        if let Ok(token) = scrim_token {
                            super::ignore_error(scrim_cleanup.RemoveClick(token));
                        }
                        if let Ok(token) = key_token {
                            super::ignore_error(grid_cleanup.RemovePreviewKeyDown(token));
                        }
                        super::ignore_error(content_shell_cleanup.SetIsHitTestVisible(true));
                        super::ignore_error(content_shell_cleanup.SetIsEnabled(true));
                        restore_uia_subtree(&mut isolated_uia.borrow_mut());
                        DRAWERS.with(|drawers| {
                            drawers.borrow_mut().remove(&id);
                        });
                        drop(drawer_host);
                        drop(content_host);
                    });
                }

                grid
            },
            |grid: Grid| super::to_element(&grid),
            |_, _| {},
            modifier,
            &super::VIEW_REGISTRY_KEY,
        )
        .setup_in_component(ctx);
    }
}
