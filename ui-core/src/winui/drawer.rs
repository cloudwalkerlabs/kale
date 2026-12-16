use super::label::color_brush;
use crate::widgets::{
    Color, DrawerPlatform, LAYOUT_DIRECTION, LayoutDirection, NativeView, NavigationDrawer,
    mount_drawer_panes,
};
use naui_winui3::Microsoft::UI::Xaml::Automation::AutomationProperties;
use naui_winui3::Microsoft::UI::Xaml::Controls::{Border, Button, Grid};
use naui_winui3::Microsoft::UI::Xaml::Input::KeyEventHandler;
use naui_winui3::Microsoft::UI::Xaml::{
    CornerRadius, FlowDirection, HorizontalAlignment, RoutedEventHandler, Thickness,
    VerticalAlignment, Visibility,
};
use reactive_core::{SetupContext, Signal, StoredSignal};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use windows::System::VirtualKey;

thread_local! {
    static DRAWERS: RefCell<HashMap<usize, StoredSignal<bool>>> = RefCell::new(HashMap::new());
}
static NEXT_ID: AtomicUsize = AtomicUsize::new(0);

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
                    super::ignore_error(children.Append(&content_view));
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
                    drawers.borrow_mut().insert(id, open.clone());
                });

                let scrim_token = scrim.Click(&RoutedEventHandler::new(move |_, _| {
                    DRAWERS.with(|drawers| {
                        if let Some(open) = drawers.borrow().get(&id) {
                            open.update_if_changes(false);
                        }
                    });
                    Ok(())
                }));

                let key_token = grid.PreviewKeyDown(&KeyEventHandler::new(move |_, args| {
                    if let Some(args) = args.as_ref()
                        && args.Key().is_ok_and(|key| key == VirtualKey::Escape)
                    {
                        let closed = DRAWERS.with(|drawers| {
                            if let Some(open) = drawers.borrow().get(&id)
                                && open.read()
                            {
                                open.update_if_changes(false);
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

                {
                    let content_eff = content_view.clone();
                    let scrim_eff = scrim.clone();
                    let pane_eff = pane.clone();
                    let open_eff = open.clone();
                    ctx.create_effect(move |_, _| {
                        let is_open = open_eff.read();
                        let vis = if is_open {
                            Visibility::Visible
                        } else {
                            Visibility::Collapsed
                        };
                        super::ignore_error(scrim_eff.SetVisibility(vis));
                        super::ignore_error(pane_eff.SetVisibility(vis));
                        super::ignore_error(content_eff.SetIsHitTestVisible(!is_open));
                    });
                }

                {
                    let grid_cleanup = grid.clone();
                    let scrim_cleanup = scrim.clone();
                    ctx.on_cleanup(move || {
                        if let Ok(token) = scrim_token {
                            super::ignore_error(scrim_cleanup.RemoveClick(token));
                        }
                        if let Ok(token) = key_token {
                            super::ignore_error(grid_cleanup.RemovePreviewKeyDown(token));
                        }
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
