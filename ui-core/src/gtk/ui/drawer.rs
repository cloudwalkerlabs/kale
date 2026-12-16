use crate::widgets::{
    DrawerPlatform, LAYOUT_DIRECTION, LayoutDirection, NativeView, NavigationDrawer,
    mount_drawer_panes,
};
use gtk4::{gdk, glib, prelude::*};
use reactive_core::{SetupContext, Signal};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

const MIN_SCRIM_WIDTH: i32 = 56;
const SLIDE_DURATION_US: i64 = 180_000;
const SCRIM_CSS: &str = ".reactive-drawer-scrim { background-color: rgba(0, 0, 0, 0.36); }";

/// Computes `(x, y, width, height)` for the drawer pane inside a host of size
/// `(host_w, host_h)` at animation `progress` in `0.0..=1.0`.
///
/// The pane always keeps its clamped settled width (leaving at least a 56 px
/// tappable scrim) throughout the slide animation so drawer content never
/// reflows or scales mid-transition. In LTR it translates from `-w` to `0`; in
/// RTL it translates from `host_w` to `host_w - w`.
fn drawer_allocation_rect(
    preferred: i32,
    host_w: i32,
    host_h: i32,
    rtl: bool,
    progress: f64,
) -> (i32, i32, i32, i32) {
    let clamped_w = if host_w > 0 {
        let max_w = (host_w - MIN_SCRIM_WIDTH).max(1);
        preferred.max(1).min(max_w)
    } else {
        preferred.max(1)
    };
    let p = progress.clamp(0.0, 1.0);
    let x = if rtl {
        host_w.max(clamped_w) - (p * clamped_w as f64).round() as i32
    } else {
        -((1.0 - p) * clamped_w as f64).round() as i32
    };
    (x, 0, clamped_w, host_h.max(0))
}

fn ease_out_cubic(t: f64) -> f64 {
    let inv = 1.0 - t.clamp(0.0, 1.0);
    1.0 - inv * inv * inv
}

fn should_animate_slide(is_mapped: bool, enable_animations: bool, reduced_motion: bool) -> bool {
    is_mapped && enable_animations && !reduced_motion
}

/// Checks GTK 4.22+'s `gtk-interface-reduced-motion` setting via GObject
/// property introspection so we honor reduced motion whenever the runtime GTK
/// version exposes it without requiring a newer `gtk4` crate feature.
fn settings_requests_reduced_motion(settings: &gtk4::Settings) -> bool {
    let Some(pspec) = settings.find_property("gtk-interface-reduced-motion") else {
        return false;
    };
    let val = settings.property_value("gtk-interface-reduced-motion");
    if let Some(enum_class) = glib::EnumClass::with_type(pspec.value_type()) {
        // SAFETY: `val` was returned for `pspec` whose type is this `GEnum`.
        let raw = unsafe { glib::gobject_ffi::g_value_get_enum(val.as_ptr()) };
        return enum_class.value(raw).is_some_and(|v| v.nick() == "reduce");
    }
    val.get::<bool>().unwrap_or(false)
}

fn animations_enabled(widget: &impl IsA<gtk4::Widget>) -> bool {
    let settings = widget.settings();
    should_animate_slide(
        true,
        settings.is_gtk_enable_animations(),
        settings_requests_reduced_motion(&settings),
    )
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
                overlay.set_overflow(gtk4::Overflow::Hidden);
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

                // Animate a fixed-width pane directly inside GtkOverlay so the
                // drawer content always lays out at its clamped settled width
                // throughout open/close slides in both LTR and RTL.
                let pane = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
                pane.set_hexpand(true);
                pane.set_vexpand(true);
                pane.set_visible(false);
                pane.set_can_target(false);
                pane.set_can_focus(false);
                pane.set_sensitive(false);
                drawer_view.set_hexpand(true);
                drawer_view.set_vexpand(true);
                pane.append(&drawer_view);
                overlay.add_overlay(&pane);

                let rtl_override: Rc<Cell<Option<bool>>> = Rc::new(Cell::new(None));
                let progress: Rc<Cell<f64>> = Rc::new(Cell::new(0.0));
                let anim_gen: Rc<Cell<u64>> = Rc::new(Cell::new(0));
                {
                    let scrim_weak = scrim.downgrade();
                    let pane_weak = pane.downgrade();
                    let rtl_pos = rtl_override.clone();
                    let progress_pos = progress.clone();
                    overlay.connect_get_child_position(move |overlay, widget| {
                        let alloc_w = overlay.width();
                        let alloc_h = overlay.height();
                        if scrim_weak
                            .upgrade()
                            .is_some_and(|s| s.upcast_ref::<gtk4::Widget>() == widget)
                        {
                            return Some(gdk::Rectangle::new(0, 0, alloc_w.max(0), alloc_h.max(0)));
                        }
                        if pane_weak
                            .upgrade()
                            .is_some_and(|p| p.upcast_ref::<gtk4::Widget>() == widget)
                        {
                            let is_rtl = rtl_pos
                                .get()
                                .unwrap_or_else(|| overlay.direction() == gtk4::TextDirection::Rtl);
                            let (x, y, w, h) = drawer_allocation_rect(
                                drawer_width,
                                alloc_w,
                                alloc_h,
                                is_rtl,
                                progress_pos.get(),
                            );
                            return Some(gdk::Rectangle::new(x, y, w, h));
                        }
                        None
                    });
                }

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
                        pane_dir.set_direction(text_dir);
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
                    let pane_eff = pane.clone();
                    let drawer_eff = drawer_view.clone();
                    let previous_focus = previous_focus.clone();
                    let was_open = was_open.clone();
                    let progress_eff = progress.clone();
                    let anim_gen_eff = anim_gen.clone();
                    let open = open.clone();
                    ctx.create_effect(move |_, _| {
                        let is_open = open.read();
                        if was_open.replace(is_open) == is_open {
                            return;
                        }
                        let generation = anim_gen_eff.get().wrapping_add(1);
                        anim_gen_eff.set(generation);

                        let target = if is_open { 1.0 } else { 0.0 };
                        let start = progress_eff.get();

                        if is_open {
                            let prev = overlay_eff
                                .root()
                                .and_then(|root| root.focus())
                                .map(|w| w.downgrade());
                            *previous_focus.borrow_mut() = prev;
                            content_eff.set_can_target(false);
                            content_eff.set_sensitive(false);
                            scrim_eff.set_visible(true);
                            pane_eff.set_can_target(true);
                            pane_eff.set_can_focus(true);
                            pane_eff.set_sensitive(true);
                            pane_eff.set_visible(true);
                            drawer_eff.child_focus(gtk4::DirectionType::TabForward);
                        } else {
                            scrim_eff.set_visible(false);
                            pane_eff.set_can_target(false);
                            pane_eff.set_can_focus(false);
                            pane_eff.set_sensitive(false);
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

                        if !overlay_eff.is_mapped() || !animations_enabled(&overlay_eff) {
                            progress_eff.set(target);
                            if !is_open {
                                pane_eff.set_visible(false);
                            }
                            overlay_eff.queue_allocate();
                            return;
                        }

                        let start_time: Rc<Cell<Option<i64>>> = Rc::new(Cell::new(None));
                        let progress_tick = progress_eff.clone();
                        let anim_gen_tick = anim_gen_eff.clone();
                        let pane_weak = pane_eff.downgrade();
                        overlay_eff.add_tick_callback(move |overlay, clock| {
                            if anim_gen_tick.get() != generation {
                                return glib::ControlFlow::Break;
                            }
                            let now = clock.frame_time();
                            let t0 = match start_time.get() {
                                Some(t0) => t0,
                                None => {
                                    start_time.set(Some(now));
                                    now
                                }
                            };
                            let frac =
                                ((now - t0) as f64 / SLIDE_DURATION_US as f64).clamp(0.0, 1.0);
                            let eased = ease_out_cubic(frac);
                            progress_tick.set(start + (target - start) * eased);
                            overlay.queue_allocate();
                            if frac >= 1.0 {
                                if !is_open && let Some(pane) = pane_weak.upgrade() {
                                    pane.set_visible(false);
                                }
                                glib::ControlFlow::Break
                            } else {
                                glib::ControlFlow::Continue
                            }
                        });
                    });
                }

                ctx.on_cleanup(move || {
                    anim_gen.set(anim_gen.get().wrapping_add(1));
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
    use super::{drawer_allocation_rect, should_animate_slide};

    #[test]
    fn narrow_host_clamps_drawer_width_and_leaves_tappable_scrim() {
        assert_eq!(
            drawer_allocation_rect(300, 280, 600, false, 1.0),
            (0, 0, 224, 600)
        );
        assert_eq!(
            drawer_allocation_rect(300, 280, 600, true, 1.0),
            (56, 0, 224, 600)
        );
    }

    #[test]
    fn mid_slide_keeps_settled_width_and_translates_in_ltr_and_rtl() {
        // Narrow 280 px host (settled_w = 224): width stays 224 at 0%, 50%, 100%.
        assert_eq!(
            drawer_allocation_rect(300, 280, 600, false, 0.0),
            (-224, 0, 224, 600)
        );
        assert_eq!(
            drawer_allocation_rect(300, 280, 600, false, 0.5),
            (-112, 0, 224, 600)
        );
        assert_eq!(
            drawer_allocation_rect(300, 280, 600, true, 0.0),
            (280, 0, 224, 600)
        );
        assert_eq!(
            drawer_allocation_rect(300, 280, 600, true, 0.5),
            (168, 0, 224, 600)
        );
    }

    #[test]
    fn rtl_places_drawer_flush_against_right_edge() {
        assert_eq!(
            drawer_allocation_rect(280, 780, 680, false, 1.0),
            (0, 0, 280, 680)
        );
        assert_eq!(
            drawer_allocation_rect(280, 780, 680, true, 1.0),
            (500, 0, 280, 680)
        );
    }

    #[test]
    fn slide_animation_respects_mapped_animations_and_reduced_motion() {
        assert!(should_animate_slide(true, true, false));
        assert!(!should_animate_slide(false, true, false));
        assert!(!should_animate_slide(true, false, false));
        assert!(!should_animate_slide(true, true, true));
    }
}
