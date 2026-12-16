use crate::widgets::{
    DrawerPlatform, LAYOUT_DIRECTION, LayoutDirection, NativeView, NavigationDrawer,
    mount_drawer_panes,
};
use naui_winui3::Microsoft::UI::Xaml::Controls::{
    LightDismissOverlayMode, SplitView, SplitViewDisplayMode, SplitViewPanePlacement,
};
use naui_winui3::Microsoft::UI::Xaml::Input::FocusManager;
use naui_winui3::Microsoft::UI::Xaml::{FlowDirection, FocusState, FrameworkElement};
use reactive_core::{SetupContext, Signal, StoredSignal};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use windows::Foundation::TypedEventHandler;
use windows_core::{IInspectable, Interface};

struct DrawerEntry {
    open: StoredSignal<bool>,
    previous_focus: RefCell<Option<IInspectable>>,
}

thread_local! {
    static DRAWERS: RefCell<HashMap<usize, DrawerEntry>> = RefCell::new(HashMap::new());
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

                let split = SplitView::new().expect("failed to create WinUI SplitView");
                super::ignore_error(split.SetDisplayMode(SplitViewDisplayMode::Overlay));
                super::ignore_error(split.SetPanePlacement(SplitViewPanePlacement::Left));
                super::ignore_error(split.SetOpenPaneLength(drawer_width));
                super::ignore_error(split.SetLightDismissOverlayMode(LightDismissOverlayMode::On));
                super::ignore_error(split.SetContent(&content_view));
                super::ignore_error(split.SetPane(&drawer_view));

                if let Some(dir) = layout_dir {
                    let split_dir = split.clone();
                    ctx.create_effect(move |_, _| {
                        let flow = if dir.read() == LayoutDirection::Rtl {
                            FlowDirection::RightToLeft
                        } else {
                            FlowDirection::LeftToRight
                        };
                        super::ignore_error(split_dir.SetFlowDirection(flow));
                    });
                }

                let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
                DRAWERS.with(|drawers| {
                    drawers.borrow_mut().insert(
                        id,
                        DrawerEntry {
                            open: open.clone(),
                            previous_focus: RefCell::new(None),
                        },
                    );
                });

                let opening_token = split.PaneOpening(
                    &TypedEventHandler::<SplitView, IInspectable>::new(move |sender, _| {
                        if let Some(split) = sender.as_ref()
                            && let Ok(xaml_root) = split.XamlRoot()
                            && let Ok(focused) = FocusManager::GetFocusedElementWithRoot(&xaml_root)
                        {
                            DRAWERS.with(|drawers| {
                                if let Some(entry) = drawers.borrow().get(&id) {
                                    *entry.previous_focus.borrow_mut() = Some(focused);
                                }
                            });
                        }
                        Ok(())
                    }),
                );

                let closed_token = split.PaneClosed(
                    &TypedEventHandler::<SplitView, IInspectable>::new(move |_, _| {
                        let prev = DRAWERS.with(|drawers| {
                            drawers.borrow().get(&id).map(|entry| {
                                entry.open.update_if_changes(false);
                                entry.previous_focus.borrow_mut().take()
                            })
                        });
                        if let Some(Some(prev)) = prev
                            && let Ok(el) = prev.cast::<FrameworkElement>()
                            && el.IsLoaded().unwrap_or(false)
                        {
                            let _ = el.Focus(FocusState::Programmatic);
                        }
                        Ok(())
                    }),
                );

                {
                    let split_eff = split.clone();
                    let open_eff = open.clone();
                    ctx.create_effect(move |_, _| {
                        let should_open = open_eff.read();
                        let is_open = split_eff.IsPaneOpen().unwrap_or(false);
                        if should_open != is_open {
                            super::ignore_error(split_eff.SetIsPaneOpen(should_open));
                        }
                    });
                }

                {
                    let split_cleanup = split.clone();
                    ctx.on_cleanup(move || {
                        if let Ok(token) = opening_token {
                            super::ignore_error(split_cleanup.RemovePaneOpening(token));
                        }
                        if let Ok(token) = closed_token {
                            super::ignore_error(split_cleanup.RemovePaneClosed(token));
                        }
                        DRAWERS.with(|drawers| {
                            drawers.borrow_mut().remove(&id);
                        });
                        drop(drawer_host);
                        drop(content_host);
                    });
                }

                split
            },
            |split: SplitView| super::to_element(&split),
            |_, _| {},
            modifier,
            &super::VIEW_REGISTRY_KEY,
        )
        .setup_in_component(ctx);
    }
}
