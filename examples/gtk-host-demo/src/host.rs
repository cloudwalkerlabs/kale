use gtk4::glib;
use gtk4::prelude::*;
use kale::platform::gtk::gtk4;
use kale::platform::gtk::{MountedView, mount_view};
use kale::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

const WIDE_BREAKPOINT: f32 = 560.0;

#[derive(Default)]
struct SharedCounters {
    host_pushes: Cell<u32>,
    kale_clicks: Cell<u32>,
    mount_generation: Cell<u32>,
    slider_value: Cell<usize>,
    sync_enabled: Cell<bool>,
}

struct HostUi {
    app: gtk4::Application,
    window: gtk4::ApplicationWindow,
    stack: gtk4::Stack,
    pane_container: gtk4::Box,
    native_sibling_bar: gtk4::Box,
    native_summary_label: gtk4::Label,
    sibling_status_label: gtk4::Label,
    toggle_mount_button: gtk4::Button,
    host_push_button: gtk4::Button,
    counters: Rc<SharedCounters>,
    mounted: RefCell<Option<MountedView>>,
    host_push_signal: RefCell<Option<StoredSignal<u32>>>,
}

impl HostUi {
    fn build(app: &gtk4::Application) -> Rc<Self> {
        let counters = Rc::new(SharedCounters {
            host_pushes: Cell::new(0),
            kale_clicks: Cell::new(0),
            mount_generation: Cell::new(0),
            slider_value: Cell::new(35),
            sync_enabled: Cell::new(true),
        });

        let window = gtk4::ApplicationWindow::builder()
            .application(app)
            .title("Existing GTK App + Embedded Kale Pane")
            .default_width(720)
            .default_height(480)
            .build();

        let stack = gtk4::Stack::new();
        stack.set_transition_type(gtk4::StackTransitionType::Crossfade);
        stack.set_transition_duration(120);
        stack.set_hexpand(true);
        stack.set_vexpand(true);

        let header = gtk4::HeaderBar::new();
        let switcher = gtk4::StackSwitcher::new();
        switcher.set_stack(Some(&stack));
        header.set_title_widget(Some(&switcher));
        window.set_titlebar(Some(&header));

        // --- Page 1: Pure native GTK content owned by the host app ---
        let native_page = gtk4::Box::new(gtk4::Orientation::Vertical, 14);
        native_page.set_margin_top(24);
        native_page.set_margin_bottom(24);
        native_page.set_margin_start(24);
        native_page.set_margin_end(24);

        let native_title = gtk4::Label::new(Some("Native GTK Application Host"));
        native_title.set_xalign(0.0);
        native_title.add_css_class("title-1");

        let native_desc = gtk4::Label::new(Some(
            "This window, its HeaderBar, StackSwitcher navigation, and GLib main loop are owned \
             by an existing gtk4::Application. Switch to the Kale Pane tab to interact with an \
             embedded reactive Kale subtree mounted via kale::platform::gtk::mount_view.",
        ));
        native_desc.set_wrap(true);
        native_desc.set_xalign(0.0);

        let native_summary_label = gtk4::Label::new(None);
        native_summary_label.set_xalign(0.0);
        native_summary_label.add_css_class("heading");

        let native_actions = gtk4::Box::new(gtk4::Orientation::Horizontal, 10);
        let native_push_btn = gtk4::Button::with_label("Push Host Update (+1)");
        native_push_btn.add_css_class("suggested-action");
        let open_kale_btn = gtk4::Button::with_label("Open Kale Pane");
        native_actions.append(&native_push_btn);
        native_actions.append(&open_kale_btn);

        native_page.append(&native_title);
        native_page.append(&native_desc);
        native_page.append(&native_summary_label);
        native_page.append(&native_actions);
        stack.add_titled(&native_page, Some("native"), "Native GTK");

        // --- Page 2: Existing GTK container hosting a native sibling + Kale pane ---
        let pane_container = gtk4::Box::new(gtk4::Orientation::Vertical, 12);
        pane_container.set_margin_top(16);
        pane_container.set_margin_bottom(16);
        pane_container.set_margin_start(16);
        pane_container.set_margin_end(16);
        pane_container.set_hexpand(true);
        pane_container.set_vexpand(true);

        let native_sibling_bar = gtk4::Box::new(gtk4::Orientation::Vertical, 8);
        native_sibling_bar.add_css_class("card");
        native_sibling_bar.set_margin_bottom(4);

        let bar_inner = gtk4::Box::new(gtk4::Orientation::Horizontal, 10);
        bar_inner.set_margin_top(12);
        bar_inner.set_margin_bottom(12);
        bar_inner.set_margin_start(14);
        bar_inner.set_margin_end(14);

        let status_col = gtk4::Box::new(gtk4::Orientation::Vertical, 2);
        status_col.set_hexpand(true);
        let bar_heading = gtk4::Label::new(Some("Native GTK Sibling Toolbar"));
        bar_heading.set_xalign(0.0);
        bar_heading.add_css_class("heading");
        let sibling_status_label = gtk4::Label::new(None);
        sibling_status_label.set_xalign(0.0);
        sibling_status_label.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        sibling_status_label.add_css_class("dim-label");
        status_col.append(&bar_heading);
        status_col.append(&sibling_status_label);

        let host_push_button = gtk4::Button::with_label("Host Push +1");
        let toggle_mount_button = gtk4::Button::with_label("Unmount Kale Pane");

        bar_inner.append(&status_col);
        bar_inner.append(&host_push_button);
        bar_inner.append(&toggle_mount_button);
        native_sibling_bar.append(&bar_inner);

        pane_container.append(&native_sibling_bar);
        stack.add_titled(&pane_container, Some("kale"), "Kale Pane");

        // Outer shell with a persistent native footer so host continuity is obvious.
        let root_box = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        root_box.append(&stack);
        let separator = gtk4::Separator::new(gtk4::Orientation::Horizontal);
        root_box.append(&separator);
        let footer = gtk4::Label::new(Some(
            "Host gtk4::Application owns the window, navigation, and GLib main loop",
        ));
        footer.set_xalign(0.0);
        footer.set_margin_top(8);
        footer.set_margin_bottom(8);
        footer.set_margin_start(16);
        footer.set_margin_end(16);
        footer.add_css_class("dim-label");
        root_box.append(&footer);

        window.set_child(Some(&root_box));

        let ui = Rc::new(Self {
            app: app.clone(),
            window,
            stack,
            pane_container,
            native_sibling_bar,
            native_summary_label,
            sibling_status_label,
            toggle_mount_button,
            host_push_button,
            counters,
            mounted: RefCell::new(None),
            host_push_signal: RefCell::new(None),
        });

        // Wire native buttons.
        {
            let ui_ref = Rc::clone(&ui);
            native_push_btn.connect_clicked(move |_| ui_ref.push_host_update());
        }
        {
            let ui_ref = Rc::clone(&ui);
            ui.host_push_button
                .connect_clicked(move |_| ui_ref.push_host_update());
        }
        {
            let ui_ref = Rc::clone(&ui);
            open_kale_btn.connect_clicked(move |_| {
                ui_ref.stack.set_visible_child_name("kale");
            });
        }
        {
            let ui_ref = Rc::clone(&ui);
            ui.toggle_mount_button.connect_clicked(move |_| {
                if ui_ref.is_pane_mounted() {
                    ui_ref.unmount_pane();
                } else {
                    ui_ref.mount_pane();
                }
            });
        }

        // Forward host window lifecycle changes to the embedded Kale pane.
        let forward_lifecycle = {
            let ui_weak = Rc::downgrade(&ui);
            move |window: &gtk4::ApplicationWindow| {
                if let Some(ui) = ui_weak.upgrade() {
                    ui.sync_lifecycle(window);
                }
            }
        };
        ui.window
            .connect_is_active_notify(forward_lifecycle.clone());
        ui.window.connect_visible_notify(forward_lifecycle);

        // Mount the initial Kale pane into `pane_container` alongside `native_sibling_bar`.
        ui.mount_pane();
        ui
    }

    fn current_lifecycle(window: &gtk4::ApplicationWindow) -> AppLifecycle {
        if window.is_active() {
            AppLifecycle::Active
        } else if window.is_visible() {
            AppLifecycle::Inactive
        } else {
            AppLifecycle::Background
        }
    }

    fn sync_lifecycle(&self, window: &gtk4::ApplicationWindow) {
        if let Some(mounted) = self.mounted.borrow().as_ref() {
            mounted.set_lifecycle(Self::current_lifecycle(window));
        }
    }

    fn is_pane_mounted(&self) -> bool {
        self.mounted
            .borrow()
            .as_ref()
            .is_some_and(MountedView::is_mounted)
    }

    fn refresh_native_labels(&self) {
        let host_pushes = self.counters.host_pushes.get();
        let kale_clicks = self.counters.kale_clicks.get();
        let generation = self.counters.mount_generation.get();
        let mounted = self.is_pane_mounted();

        self.native_summary_label.set_text(&format!(
            "Host pushes: {host_pushes}  |  Kale clicks: {kale_clicks}  |  Pane: {}",
            if mounted {
                format!("Mounted (#{generation})")
            } else {
                format!("Unmounted (last #{generation})")
            }
        ));

        if mounted {
            self.sibling_status_label.set_text(&format!(
                "Mounted Kale pane #{generation} below • Host pushes: {host_pushes} • Kale clicks: {kale_clicks}"
            ));
            self.toggle_mount_button.set_label("Unmount Kale Pane");
        } else {
            self.sibling_status_label.set_text(&format!(
                "Kale pane #{generation} unmounted • Native sibling survived • Host gtk4::Application still running"
            ));
            self.toggle_mount_button.set_label("Remount Kale Pane");
        }
    }

    fn push_host_update(&self) {
        let next = self.counters.host_pushes.get() + 1;
        self.counters.host_pushes.set(next);
        if let Some(signal) = self.host_push_signal.borrow().as_ref() {
            signal.update(next);
        }
        self.refresh_native_labels();
    }

    fn mount_pane(self: &Rc<Self>) {
        // Dispose any previous pane before mounting a fresh one.
        self.unmount_pane();

        let generation = self.counters.mount_generation.get() + 1;
        self.counters.mount_generation.set(generation);

        let initial_host_pushes = self.counters.host_pushes.get();
        let initial_kale_clicks = self.counters.kale_clicks.get();
        let initial_slider = self.counters.slider_value.get();
        let initial_sync = self.counters.sync_enabled.get();

        let counters = Rc::clone(&self.counters);
        let ui_weak = Rc::downgrade(self);
        let mut captured_host_signal = None;

        let mounted = mount_view(&self.pane_container, |ctx| {
            let host_pushes = ctx.create_signal(initial_host_pushes);
            captured_host_signal = Some(host_pushes.clone());

            let kale_clicks = ctx.create_signal(initial_kale_clicks);
            let slider_value = ctx.create_signal(initial_slider);
            let sync_enabled = ctx.create_signal(initial_sync);

            let bounds = ctx
                .use_context(&CONTENT_BOUNDS)
                .expect("CONTENT_BOUNDS provided by gtk::mount_view");
            let lifecycle = ctx
                .use_context(&APP_LIFECYCLE)
                .expect("APP_LIFECYCLE provided by gtk::mount_view");
            let scheme = ctx
                .use_context(&COLOR_SCHEME)
                .expect("COLOR_SCHEME provided by gtk::mount_view");
            let locale = ctx
                .use_context(&LOCALE)
                .expect("LOCALE provided by gtk::mount_view");
            let direction = ctx
                .use_context(&LAYOUT_DIRECTION)
                .expect("LAYOUT_DIRECTION provided by gtk::mount_view");

            let has_notifications = use_notifications(ctx).is_some();
            let has_external_apps = use_external_apps(ctx).is_some();

            let increment_kale = {
                let kale_clicks = kale_clicks.clone();
                let counters = Rc::clone(&counters);
                let ui_weak = ui_weak.clone();
                Rc::new(move || {
                    let next = kale_clicks.read() + 1;
                    kale_clicks.update(next);
                    counters.kale_clicks.set(next);
                    if let Some(ui) = ui_weak.upgrade() {
                        ui.refresh_native_labels();
                    }
                })
            };

            // Scoped keyboard shortcut: active only while focus is inside the Kale pane.
            let shortcut_increment = Rc::clone(&increment_kale);
            register_shortcut(ctx, KeyShortcut::primary(Key::char('k')), move || {
                shortcut_increment();
                true
            });

            let flex_props = {
                let bounds = bounds.clone();
                move || {
                    let wide = bounds.read().width >= WIDE_BREAKPOINT;
                    FlexProps {
                        direction: if wide {
                            FlexDirection::Row
                        } else {
                            FlexDirection::Column
                        },
                        gap: FlexUnit::Absolute(12),
                        ..Default::default()
                    }
                }
            };

            let card_surface = {
                let scheme = scheme.clone();
                move || match scheme.read() {
                    ColorScheme::Dark => SurfaceStyle {
                        background: Some(Color::rgba(1.0, 1.0, 1.0, 0.06)),
                        corner_radius: 10.0,
                        border: Some((1.0, Color::rgba(1.0, 1.0, 1.0, 0.14))),
                        opacity: 1.0,
                    },
                    ColorScheme::Light => SurfaceStyle {
                        background: Some(Color::rgba(0.06, 0.09, 0.16, 0.04)),
                        corner_radius: 10.0,
                        border: Some((1.0, Color::rgba(0.06, 0.09, 0.16, 0.12))),
                        opacity: 1.0,
                    },
                }
            };

            let counters_text = {
                let host_pushes = host_pushes.clone();
                let kale_clicks = kale_clicks.clone();
                move || {
                    let h = host_pushes.read();
                    let k = kale_clicks.read();
                    format!("Host: {h}  •  Kale: {k}  •  Total: {}", h + k)
                }
            };

            let progress_signal = slider_value.clone();

            let slider_label = {
                let slider_value = slider_value.clone();
                let sync_enabled = sync_enabled.clone();
                move || {
                    let state = if sync_enabled.read() {
                        "Live"
                    } else {
                        "Paused"
                    };
                    format!("Kale Slider: {}% ({state})", slider_value.read())
                }
            };

            let on_toggle = {
                let sync_enabled = sync_enabled.clone();
                let counters = Rc::clone(&counters);
                move |value: bool| {
                    sync_enabled.update(value);
                    counters.sync_enabled.set(value);
                }
            };

            let on_slider = {
                let slider_value = slider_value.clone();
                let counters = Rc::clone(&counters);
                move |value: usize| {
                    slider_value.update(value);
                    counters.slider_value.set(value);
                }
            };

            let bounds_text = {
                let bounds = bounds.clone();
                move || {
                    let b = bounds.read();
                    let mode = if b.width >= WIDE_BREAKPOINT {
                        "Wide"
                    } else {
                        "Compact"
                    };
                    format!("Viewport: {:.0} × {:.0} px ({mode})", b.width, b.height)
                }
            };
            let lifecycle_text = move || format!("Lifecycle: {:?}", lifecycle.read());
            let scheme_text = {
                let scheme = scheme.clone();
                move || format!("Color scheme: {:?}", scheme.read())
            };
            let locale_text = move || format!("Locale: {} ({:?})", locale.read(), direction.read());
            let services_text = format!(
                "Host services: notifications={}, external_apps={}",
                if has_notifications { "yes" } else { "none" },
                if has_external_apps { "yes" } else { "none" },
            );

            let right_surface = card_surface.clone();

            ctx.child(
                Flex::new(flex_props)
                    .with_child(move |flex| {
                        Flex::new(
                            FlexProps {
                                direction: FlexDirection::Column,
                                gap: FlexUnit::Absolute(10),
                                ..Default::default()
                            }
                            .into_signal(),
                        )
                        .surface_style(card_surface)
                        .modifier(
                            Modifier::new()
                                .with(flex.flex_grow(), 1.0f32)
                                .paddings(EdgeInsets::all(14)),
                        )
                        .with_child(move |_| {
                            Label::new(format!("Kale Pane (Mount #{generation})"))
                                .font_size(16.0)
                                .font_weight(FontWeight::Semibold.into_signal())
                        })
                        .with_child(move |_| Label::new(counters_text).font_size(13.0))
                        .with_child(move |_| {
                            Button::new("Increment Kale (Ctrl+K)", move || increment_kale())
                                .role(ButtonRole::Primary)
                                .modifier(Modifier::new().height(34usize))
                        })
                        .with_child(move |_| {
                            Flex::new(
                                FlexProps {
                                    direction: FlexDirection::Row,
                                    align_items: AlignItems::Center,
                                    justify_content: JustifyContent::SpaceBetween,
                                    gap: FlexUnit::Absolute(8),
                                    ..Default::default()
                                }
                                .into_signal(),
                            )
                            .with_child(move |_| Label::new(slider_label).font_size(12.5))
                            .with_child(move |_| Toggle::new(sync_enabled, on_toggle))
                        })
                        .with_child(move |_| {
                            Slider::new(slider_value, (0usize..100usize).into_signal(), on_slider)
                        })
                        .with_child(move |_| ProgressIndicator::new_bar(progress_signal))
                    })
                    .with_child(move |flex| {
                        Flex::new(
                            FlexProps {
                                direction: FlexDirection::Column,
                                gap: FlexUnit::Absolute(8),
                                ..Default::default()
                            }
                            .into_signal(),
                        )
                        .surface_style(right_surface)
                        .modifier(
                            Modifier::new()
                                .with(flex.flex_grow(), 1.0f32)
                                .paddings(EdgeInsets::all(14)),
                        )
                        .with_child(|_| {
                            Label::new("Embedded Host Context")
                                .font_size(15.0)
                                .font_weight(FontWeight::Semibold.into_signal())
                        })
                        .with_child(move |_| Label::new(bounds_text).font_size(12.5))
                        .with_child(move |_| Label::new(lifecycle_text).font_size(12.5))
                        .with_child(move |_| Label::new(scheme_text).font_size(12.5))
                        .with_child(move |_| Label::new(locale_text).font_size(12.5))
                        .with_child(move |_| {
                            Label::new(services_text)
                                .font_size(12.0)
                                .max_lines(None.into_signal())
                        })
                    }),
            );
        });

        mounted.set_lifecycle(Self::current_lifecycle(&self.window));
        *self.host_push_signal.borrow_mut() = captured_host_signal;
        *self.mounted.borrow_mut() = Some(mounted);
        self.refresh_native_labels();
    }

    fn unmount_pane(&self) {
        self.host_push_signal.borrow_mut().take();
        self.mounted.borrow_mut().take();
        self.refresh_native_labels();
    }
}

pub fn run() {
    let app = gtk4::Application::builder()
        .application_id("io.cloudwalkerlabs.kale.gtkhostdemo")
        .flags(gtk4::gio::ApplicationFlags::NON_UNIQUE)
        .build();

    let ui_slot: Rc<RefCell<Option<Rc<HostUi>>>> = Rc::new(RefCell::new(None));
    let ui_slot_activate = Rc::clone(&ui_slot);
    app.connect_activate(move |app| {
        let ui = HostUi::build(app);
        ui.window.present();
        #[cfg(debug_assertions)]
        maybe_schedule_screenshots(Rc::clone(&ui));
        *ui_slot_activate.borrow_mut() = Some(ui);
    });

    app.run();
    ui_slot.borrow_mut().take();
}

#[cfg(debug_assertions)]
fn capture_window_png(window: &gtk4::ApplicationWindow, path: &std::path::Path) {
    let width = window.width().max(1);
    let height = window.height().max(1);
    let paintable = gtk4::WidgetPaintable::new(Some(window));
    let snapshot = gtk4::Snapshot::new();
    paintable.snapshot(&snapshot, width as f64, height as f64);
    if let Some(node) = snapshot.to_node() {
        let renderer = gtk4::gsk::CairoRenderer::new();
        if renderer.realize(None::<&gtk4::gdk::Surface>).is_ok() {
            let rect = gtk4::graphene::Rect::new(0.0, 0.0, width as f32, height as f32);
            let texture = renderer.render_texture(&node, Some(&rect));
            let _ = texture.save_to_png(path);
            renderer.unrealize();
        }
    }
}

#[cfg(debug_assertions)]
fn maybe_schedule_screenshots(ui: Rc<HostUi>) {
    let Ok(dir) = std::env::var("KALE_GTK_HOST_SCREENSHOT_DIR") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    let _ = std::fs::create_dir_all(&dir);

    // Step 1: Capture Native GTK page.
    let ui1 = Rc::clone(&ui);
    let dir1 = dir.clone();
    glib::timeout_add_local_once(Duration::from_millis(500), move || {
        ui1.stack.set_visible_child_name("native");
        glib::timeout_add_local_once(Duration::from_millis(250), move || {
            capture_window_png(&ui1.window, &dir1.join("01-native-page.png"));

            // Step 2: Switch to Kale Pane (wide), perform host push + Kale click, capture.
            ui1.stack.set_visible_child_name("kale");
            ui1.push_host_update();
            ui1.push_host_update();
            if let Some(mounted) = ui1.mounted.borrow().as_ref()
                && let Some(button) =
                    find_button_by_label(mounted.widget(), "Increment Kale (Ctrl+K)")
            {
                button.emit_clicked();
                button.emit_clicked();
                button.emit_clicked();
            }
            if let Some(mounted) = ui1.mounted.borrow().as_ref()
                && let Some(scale) = find_widget::<gtk4::Scale>(mounted.widget())
            {
                scale.set_value(72.0);
            }

            let ui2 = Rc::clone(&ui1);
            let dir2 = dir1.clone();
            glib::timeout_add_local_once(Duration::from_millis(400), move || {
                capture_window_png(&ui2.window, &dir2.join("02-kale-pane-wide.png"));

                // Step 3: Resize to compact width and capture adaptive Kale layout.
                ui2.window.set_default_size(480, 560);
                let ui3 = Rc::clone(&ui2);
                let dir3 = dir2.clone();
                glib::timeout_add_local_once(Duration::from_millis(550), move || {
                    capture_window_png(&ui3.window, &dir3.join("03-kale-pane-compact.png"));

                    // Step 4: Unmount Kale pane and show surviving native siblings + running host.
                    ui3.window.set_default_size(720, 480);
                    ui3.unmount_pane();
                    let ui4 = Rc::clone(&ui3);
                    let dir4 = dir3.clone();
                    glib::timeout_add_local_once(Duration::from_millis(350), move || {
                        capture_window_png(&ui4.window, &dir4.join("04-kale-pane-unmounted.png"));
                        ui4.app.quit();
                    });
                });
            });
        });
    });
}

fn find_widget<T: IsA<gtk4::Widget>>(root: &gtk4::Widget) -> Option<T> {
    if let Ok(found) = root.clone().downcast::<T>() {
        return Some(found);
    }
    let mut child = root.first_child();
    while let Some(c) = child {
        if let Some(found) = find_widget::<T>(&c) {
            return Some(found);
        }
        child = c.next_sibling();
    }
    None
}

fn find_button_by_label(root: &gtk4::Widget, text: &str) -> Option<gtk4::Button> {
    if let Ok(btn) = root.clone().downcast::<gtk4::Button>()
        && btn.label().is_some_and(|label| label == text)
    {
        return Some(btn);
    }
    let mut child = root.first_child();
    while let Some(c) = child {
        if let Some(found) = find_button_by_label(&c, text) {
            return Some(found);
        }
        child = c.next_sibling();
    }
    None
}

fn collect_labels(root: &gtk4::Widget, out: &mut Vec<String>) {
    if let Ok(label) = root.clone().downcast::<gtk4::Label>() {
        out.push(label.text().to_string());
    }
    let mut child = root.first_child();
    while let Some(c) = child {
        collect_labels(&c, out);
        child = c.next_sibling();
    }
}

fn box_child_count(container: &gtk4::Box) -> usize {
    let mut count = 0;
    let mut child = container.first_child();
    while let Some(c) = child {
        count += 1;
        child = c.next_sibling();
    }
    count
}

fn drain_main_context() {
    let ctx = glib::MainContext::default();
    while ctx.iteration(false) {}
}

fn pump_until(timeout: Duration, mut predicate: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + timeout;
    let ctx = glib::MainContext::default();
    loop {
        while ctx.iteration(false) {}
        if predicate() {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Repeatable GTK check exercising the real example host (`gtk4::Application`,
/// `gtk4::ApplicationWindow`, `gtk4::Stack`, native siblings, signal updates,
/// interaction, resizing, unmount/remount, and parent-disappears-first cleanup).
pub fn check() {
    gtk4::init().expect("GTK 4 display must be available for --check");

    let app = gtk4::Application::builder()
        .application_id("io.cloudwalkerlabs.kale.gtkhostdemo.check")
        .flags(gtk4::gio::ApplicationFlags::NON_UNIQUE)
        .build();
    app.register(gtk4::gio::Cancellable::NONE)
        .expect("register host gtk4::Application");

    let ui = HostUi::build(&app);
    ui.window.present();
    drain_main_context();

    // 1. Switch between Native GTK content and the Kale Pane.
    assert_eq!(ui.stack.visible_child_name().as_deref(), Some("native"));
    ui.stack.set_visible_child_name("kale");
    assert_eq!(ui.stack.visible_child_name().as_deref(), Some("kale"));
    assert_eq!(box_child_count(&ui.pane_container), 2);
    assert!(ui.is_pane_mounted());

    // Wait for initial layout to populate CONTENT_BOUNDS through the host GLib main loop.
    assert!(
        pump_until(Duration::from_secs(2), || {
            let mut labels = Vec::new();
            if let Some(mounted) = ui.mounted.borrow().as_ref() {
                collect_labels(mounted.widget(), &mut labels);
            }
            labels.iter().any(|l| l.contains("(Wide)"))
        }),
        "expected Wide viewport bounds inside Kale pane"
    );

    // 2. Host -> Kale signal update flows through the host GLib main context.
    ui.host_push_button.emit_clicked();
    drain_main_context();
    assert_eq!(ui.counters.host_pushes.get(), 1);
    {
        let mut labels = Vec::new();
        collect_labels(ui.mounted.borrow().as_ref().unwrap().widget(), &mut labels);
        assert!(
            labels.iter().any(|l| l.contains("Host: 1")),
            "expected Kale label to reflect host push, got {labels:?}"
        );
    }

    // 3. Native interaction inside the embedded Kale pane updates both Kale and host UI.
    let old_kale_button = find_button_by_label(
        ui.mounted.borrow().as_ref().unwrap().widget(),
        "Increment Kale (Ctrl+K)",
    )
    .expect("Kale increment button");
    let old_kale_scale = find_widget::<gtk4::Scale>(ui.mounted.borrow().as_ref().unwrap().widget())
        .expect("Kale slider");

    old_kale_button.emit_clicked();
    old_kale_scale.set_value(64.0);
    drain_main_context();
    assert_eq!(ui.counters.kale_clicks.get(), 1);
    assert_eq!(ui.counters.slider_value.get(), 64);
    assert!(ui.sibling_status_label.text().contains("Kale clicks: 1"));

    // 4. Resizing updates CONTENT_BOUNDS and switches between Wide and Compact.
    ui.mounted
        .borrow()
        .as_ref()
        .unwrap()
        .widget()
        .allocate(380, 320, -1, None);
    assert!(
        pump_until(Duration::from_secs(1), || {
            let mut labels = Vec::new();
            collect_labels(ui.mounted.borrow().as_ref().unwrap().widget(), &mut labels);
            labels.iter().any(|l| l.contains("(Compact)"))
        }),
        "expected Compact viewport bounds after resize"
    );

    // 5. Unmount via the native sibling button: old callbacks stop, native sibling survives,
    //    and the host window & gtk4::Application remain running.
    let old_signal = ui.host_push_signal.borrow().clone().unwrap();
    ui.toggle_mount_button.emit_clicked();
    drain_main_context();

    assert!(!ui.is_pane_mounted());
    assert_eq!(box_child_count(&ui.pane_container), 1);
    assert_eq!(
        ui.pane_container.first_child().as_ref(),
        Some(ui.native_sibling_bar.upcast_ref())
    );
    assert!(ui.window.is_visible());
    assert_eq!(app.windows().len(), 1);

    // Clicking retained old Kale widgets or updating old signal must do nothing.
    old_kale_button.emit_clicked();
    old_kale_scale.set_value(90.0);
    old_signal.update(999u32);
    drain_main_context();
    assert_eq!(ui.counters.kale_clicks.get(), 1);
    assert_eq!(ui.counters.slider_value.get(), 64);

    // 6. Remount via the native sibling button: fresh pane inherits shared host state.
    ui.toggle_mount_button.emit_clicked();
    drain_main_context();
    assert!(ui.is_pane_mounted());
    assert_eq!(ui.counters.mount_generation.get(), 2);
    assert_eq!(box_child_count(&ui.pane_container), 2);

    let new_kale_button = find_button_by_label(
        ui.mounted.borrow().as_ref().unwrap().widget(),
        "Increment Kale (Ctrl+K)",
    )
    .expect("remounted Kale button");
    assert_ne!(old_kale_button, new_kale_button);
    new_kale_button.emit_clicked();
    drain_main_context();
    assert_eq!(ui.counters.kale_clicks.get(), 2);

    // 7. Parent disappears first: dropping a parent container before MountedView disposes
    //    immediately and stops callbacks.
    {
        let temp_parent = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        let fired = Rc::new(Cell::new(0u32));
        let fired_cb = Rc::clone(&fired);
        let mounted = mount_view(&temp_parent, |ctx| {
            ctx.child(Button::new("Ephemeral", move || {
                fired_cb.set(fired_cb.get() + 1);
            }));
        });
        let retained = find_button_by_label(mounted.widget(), "Ephemeral").unwrap();
        drop(temp_parent);
        assert!(!mounted.is_mounted());
        retained.emit_clicked();
        assert_eq!(fired.get(), 0);
        drop(mounted);
    }

    // Clean shutdown of the check window.
    ui.unmount_pane();
    ui.window.destroy();
    drain_main_context();

    println!("gtk-host-demo checks passed");
}
