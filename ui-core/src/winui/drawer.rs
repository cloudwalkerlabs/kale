use super::label::color_brush;
use crate::widgets::{
    Color, DrawerPlatform, LAYOUT_DIRECTION, LayoutDirection, NativeView, NavigationDrawer,
    mount_drawer_panes,
};
use naui_winui3::Microsoft::UI::Xaml::Automation::AutomationProperties;
use naui_winui3::Microsoft::UI::Xaml::Automation::Peers::AccessibilityView;
use naui_winui3::Microsoft::UI::Xaml::Controls::{Border, Button, ContentControl, Control, Grid};
use naui_winui3::Microsoft::UI::Xaml::Input::KeyEventHandler;
use naui_winui3::Microsoft::UI::Xaml::Media::VisualTreeHelper;
use naui_winui3::Microsoft::UI::Xaml::{
    CornerRadius, DependencyObject, FlowDirection, FocusState, HorizontalAlignment,
    RoutedEventHandler, SizeChangedEventHandler, Thickness, VerticalAlignment, Visibility,
};
use reactive_core::{SetupContext, Signal, StoredSignal};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use windows::System::VirtualKey;
use windows_core::Interface;

const MIN_SCRIM_WIDTH: f64 = 56.0;

struct DrawerState {
    open: StoredSignal<bool>,
    pane: Border,
    preferred_width: f64,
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

                let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
                DRAWERS.with(|drawers| {
                    drawers.borrow_mut().insert(
                        id,
                        DrawerState {
                            open: open.clone(),
                            pane: pane.clone(),
                            preferred_width: drawer_width,
                        },
                    );
                });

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
                            // Isolate background from pointer, keyboard, and UI Automation.
                            super::ignore_error(content_shell_eff.SetIsHitTestVisible(false));
                            super::ignore_error(content_shell_eff.SetIsEnabled(false));
                            super::ignore_error(AutomationProperties::SetAccessibilityView(
                                &content_shell_eff,
                                AccessibilityView::Raw,
                            ));
                            let moved = drawer_view_eff
                                .cast::<DependencyObject>()
                                .ok()
                                .and_then(|dep| find_first_focusable_control(&dep))
                                .and_then(|ctrl| ctrl.Focus(FocusState::Programmatic).ok())
                                .unwrap_or(false);
                            if !moved {
                                let _ = scrim_eff.Focus(FocusState::Programmatic);
                            }
                        } else {
                            super::ignore_error(scrim_eff.SetVisibility(Visibility::Collapsed));
                            super::ignore_error(pane_eff.SetVisibility(Visibility::Collapsed));
                            super::ignore_error(content_shell_eff.SetIsHitTestVisible(true));
                            super::ignore_error(content_shell_eff.SetIsEnabled(true));
                            super::ignore_error(AutomationProperties::SetAccessibilityView(
                                &content_shell_eff,
                                AccessibilityView::Control,
                            ));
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
