use crate::widgets::{
    DrawerPlatform, LAYOUT_DIRECTION, LayoutDirection, NativeView, NavigationDrawer,
    mount_drawer_panes,
};
use gtk4::{gdk, glib, prelude::*};
use reactive_core::{SetupContext, Signal};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

const MIN_SCRIM_WIDTH: i32 = 56;
const SCRIM_CSS: &str = ".reactive-drawer-scrim { background-color: rgba(0, 0, 0, 0.36); }";

/// Computes `(x, y, width, height)` for the drawer overlay inside a host of
/// size `(host_w, host_h)`, clamping width to preserve at least a 56 px
/// tappable scrim and placing the pane at the leading edge (left in LTR, right
/// in RTL).
fn drawer_allocation_rect(
    preferred: i32,
    host_w: i32,
    host_h: i32,
    rtl: bool,
) -> (i32, i32, i32, i32) {
    let clamped_w = if host_w > 0 {
        let max_w = (host_w - MIN_SCRIM_WIDTH).max(1);
        preferred.max(1).min(max_w)
    } else {
        preferred.max(1)
    };
    let x = if rtl { (host_w - clamped_w).max(0) } else { 0 };
    (x, 0, clamped_w, host_h.max(0))
}

fn install_scrim_css() {
    thread_local! {
        static INSTALLED: Cell<bool> = const { Cell::new(false) };
    }
    INSTALLED.with(|installed| {
        if installed.replace(true) {
            return;
        }
        if let Some(display) = gdk::Display::default() {
            let provider = gtk4::CssProvider::new();
            provider.load_from_string(SCRIM_CSS);
            gtk4::style_context_add_provider_for_display(
                &display,
                &provider,
                gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
        }
    });
}

impl DrawerPlatform for super::platform::Gtk {
    fn mount_drawer(ctx: &mut SetupContext, drawer: NavigationDrawer<Self>) {
        install_scrim_css();

        let modifier = drawer.view_modifier();
        let open = drawer.open;
        let drawer_width = drawer.drawer_width.round().max(1.0) as i32;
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

                let overlay = gtk4::Overlay::new();
                overlay.set_hexpand(true);
                overlay.set_vexpand(true);
                overlay.set_child(Some(&content_view));

                let scrim = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
                scrim.add_css_class("reactive-drawer-scrim");
                scrim.set_hexpand(true);
                scrim.set_vexpand(true);
                scrim.set_visible(false);
                {
                    let open_click = open.clone();
                    let click = gtk4::GestureClick::new();
                    click.connect_released(move |_, _, _, _| {
                        open_click.update_if_changes(false);
                    });
                    scrim.add_controller(click);
                }
                overlay.add_overlay(&scrim);

                // Do not set a fixed width_request on `pane`; GtkOverlay's
                // `get-child-position` signal allocates the clamped width from
                // the host's actual allocation so narrow hosts always keep a
                // tappable scrim.
                let pane = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
                pane.set_hexpand(true);
                pane.set_vexpand(true);
                drawer_view.set_hexpand(true);
                drawer_view.set_vexpand(true);
                pane.append(&drawer_view);

                let revealer = gtk4::Revealer::new();
                revealer.set_halign(gtk4::Align::Fill);
                revealer.set_valign(gtk4::Align::Fill);
                revealer.set_transition_type(gtk4::RevealerTransitionType::SlideRight);
                revealer.set_transition_duration(180);
                revealer.set_reveal_child(false);
                revealer.set_visible(false);
                revealer.set_child(Some(&pane));
                overlay.add_overlay(&revealer);

                let rtl_override: Rc<Cell<Option<bool>>> = Rc::new(Cell::new(None));
                {
                    let scrim_weak = scrim.downgrade();
                    let revealer_weak = revealer.downgrade();
                    let rtl_pos = rtl_override.clone();
                    overlay.connect_get_child_position(move |overlay, widget| {
                        let alloc_w = overlay.width();
                        let alloc_h = overlay.height();
                        if scrim_weak
                            .upgrade()
                            .is_some_and(|s| s.upcast_ref::<gtk4::Widget>() == widget)
                        {
                            return Some(gdk::Rectangle::new(0, 0, alloc_w.max(0), alloc_h.max(0)));
                        }
                        if revealer_weak
                            .upgrade()
                            .is_some_and(|r| r.upcast_ref::<gtk4::Widget>() == widget)
                        {
                            let is_rtl = rtl_pos
                                .get()
                                .unwrap_or_else(|| overlay.direction() == gtk4::TextDirection::Rtl);
                            let (x, y, w, h) =
                                drawer_allocation_rect(drawer_width, alloc_w, alloc_h, is_rtl);
                            return Some(gdk::Rectangle::new(x, y, w, h));
                        }
                        None
                    });
                }

                revealer.connect_child_revealed_notify(|rev| {
                    if !rev.reveals_child() && !rev.is_child_revealed() {
                        rev.set_visible(false);
                    }
                });

                // Escape dismisses an open drawer.
                {
                    let open_key = open.clone();
                    let key_ctrl = gtk4::EventControllerKey::new();
                    key_ctrl.set_propagation_phase(gtk4::PropagationPhase::Capture);
                    key_ctrl.connect_key_pressed(move |_, key, _, _| {
                        if key == gdk::Key::Escape && open_key.read() {
                            open_key.update_if_changes(false);
                            glib::Propagation::Stop
                        } else {
                            glib::Propagation::Proceed
                        }
                    });
                    overlay.add_controller(key_ctrl);
                }

                if let Some(dir) = layout_dir {
                    let overlay_dir = overlay.clone();
                    let revealer_dir = revealer.clone();
                    let pane_dir = pane.clone();
                    let rtl_eff = rtl_override.clone();
                    ctx.create_effect(move |_, _| {
                        let rtl = dir.read() == LayoutDirection::Rtl;
                        rtl_eff.set(Some(rtl));
                        let text_dir = if rtl {
                            gtk4::TextDirection::Rtl
                        } else {
                            gtk4::TextDirection::Ltr
                        };
                        overlay_dir.set_direction(text_dir);
                        revealer_dir.set_direction(text_dir);
                        pane_dir.set_direction(text_dir);
                        revealer_dir.set_transition_type(if rtl {
                            gtk4::RevealerTransitionType::SlideLeft
                        } else {
                            gtk4::RevealerTransitionType::SlideRight
                        });
                        overlay_dir.queue_allocate();
                    });
                }

                let previous_focus: Rc<RefCell<Option<glib::WeakRef<gtk4::Widget>>>> =
                    Rc::new(RefCell::new(None));
                let was_open = Rc::new(Cell::new(false));
                {
                    let overlay_eff = overlay.clone();
                    let content_eff = content_view.clone();
                    let scrim_eff = scrim.clone();
                    let revealer_eff = revealer.clone();
                    let drawer_eff = drawer_view.clone();
                    let previous_focus = previous_focus.clone();
                    let was_open = was_open.clone();
                    let open = open.clone();
                    ctx.create_effect(move |_, _| {
                        let is_open = open.read();
                        if was_open.replace(is_open) == is_open {
                            return;
                        }
                        if is_open {
                            let prev = overlay_eff
                                .root()
                                .and_then(|root| root.focus())
                                .map(|w| w.downgrade());
                            *previous_focus.borrow_mut() = prev;
                            content_eff.set_can_target(false);
                            content_eff.set_sensitive(false);
                            scrim_eff.set_visible(true);
                            revealer_eff.set_visible(true);
                            revealer_eff.set_reveal_child(true);
                            overlay_eff.queue_allocate();
                            drawer_eff.child_focus(gtk4::DirectionType::TabForward);
                        } else {
                            scrim_eff.set_visible(false);
                            revealer_eff.set_reveal_child(false);
                            content_eff.set_can_target(true);
                            content_eff.set_sensitive(true);
                            if let Some(prev) =
                                previous_focus.borrow_mut().take().and_then(|w| w.upgrade())
                                && prev.is_sensitive()
                                && prev.is_mapped()
                            {
                                prev.grab_focus();
                            }
                        }
                    });
                }

                ctx.on_cleanup(move || {
                    drop(drawer_host);
                    drop(content_host);
                });

                overlay
            },
            |overlay: gtk4::Overlay| overlay.upcast::<gtk4::Widget>(),
            |_, _| {},
            modifier,
            &super::VIEW_REGISTRY_KEY,
        )
        .setup_in_component(ctx);
    }
}

#[cfg(test)]
mod tests {
    use super::drawer_allocation_rect;

    #[test]
    fn narrow_host_clamps_drawer_width_and_leaves_tappable_scrim() {
        assert_eq!(
            drawer_allocation_rect(300, 280, 600, false),
            (0, 0, 224, 600)
        );
        assert_eq!(
            drawer_allocation_rect(300, 280, 600, true),
            (56, 0, 224, 600)
        );
    }

    #[test]
    fn rtl_places_drawer_flush_against_right_edge() {
        assert_eq!(
            drawer_allocation_rect(280, 780, 680, false),
            (0, 0, 280, 680)
        );
        assert_eq!(
            drawer_allocation_rect(280, 780, 680, true),
            (500, 0, 280, 680)
        );
    }
}
