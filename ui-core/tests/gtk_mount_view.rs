#[cfg(any(target_os = "macos", target_os = "linux"))]
fn main() {
    use gtk4::glib;
    use gtk4::prelude::*;
    use kale_core::{IntoSignal, Signal, StoredSignal};
    use kale_ui_core::gtk::button::Button;
    use kale_ui_core::gtk::flex::Flex;
    use kale_ui_core::gtk::label::Label;
    use kale_ui_core::gtk::pressable::Pressable;
    use kale_ui_core::gtk::slider::Slider;
    use kale_ui_core::gtk::toggle::Toggle;
    use kale_ui_core::gtk::{MountContainer, MountedView, mount_view};
    use kale_ui_core::inter_app::use_external_apps;
    use kale_ui_core::notifications::use_notifications;
    use kale_ui_core::widgets::{
        APP_LIFECYCLE, AppLifecycle, Button as _, COLOR_SCHEME, CONTENT_BOUNDS, CONTENT_INSETS,
        ContentBounds, Flex as _, FlexDirection, FlexProps, FlexUnit, LAYOUT_DIRECTION, LOCALE,
        Label as _, Pressable as _, SHORTCUT_REGISTRY, Slider as _, Toggle as _, WINDOW_INSETS,
    };
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;
    use std::time::{Duration, Instant};

    if gtk4::init().is_err() {
        eprintln!("Skipping GTK mount_view test: no display available");
        return;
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

    fn child_count(container: &gtk4::Box) -> usize {
        let mut count = 0;
        let mut child = container.first_child();
        while let Some(c) = child {
            count += 1;
            child = c.next_sibling();
        }
        count
    }

    // 1. Existing gtk4::Application owning its window, navigation stack, and
    //    main loop; mount a reactive Kale pane alongside native siblings.
    {
        let app = gtk4::Application::builder()
            .application_id("io.cloudwalkerlabs.kale.test.gtkmount")
            .flags(gtk4::gio::ApplicationFlags::NON_UNIQUE)
            .build();
        app.register(gtk4::gio::Cancellable::NONE)
            .expect("register host gtk4::Application");

        let window = gtk4::ApplicationWindow::builder()
            .application(&app)
            .title("Host App")
            .default_width(560)
            .default_height(360)
            .build();

        let stack = gtk4::Stack::new();
        let native_page = gtk4::Label::new(Some("Native GTK Page"));
        stack.add_named(&native_page, Some("native"));

        let pane_host_box = gtk4::Box::new(gtk4::Orientation::Vertical, 8);
        let native_before = gtk4::Label::new(Some("Native sibling before"));
        let native_after = gtk4::Label::new(Some("Native sibling after"));
        pane_host_box.append(&native_before);
        pane_host_box.append(&native_after);
        stack.add_named(&pane_host_box, Some("kale"));
        stack.set_visible_child_name("native");

        window.set_child(Some(&stack));
        window.present();
        drain_main_context();

        // Host switches from native page to Kale page.
        let host_clicks = Rc::new(Cell::new(0u32));
        let host_toggles = Rc::new(Cell::new(0u32));
        let host_slider_events = Rc::new(Cell::new(0u32));
        let host_presses = Rc::new(Cell::new(0u32));
        let observed_lifecycle = Rc::new(RefCell::new(Vec::<AppLifecycle>::new()));
        let observed_bounds = Rc::new(Cell::new(ContentBounds::ZERO));
        let services_ok = Rc::new(Cell::new(false));
        let async_done = Rc::new(Cell::new(false));

        let mut external_counter: Option<StoredSignal<u32>> = None;
        let mounted = mount_view(&pane_host_box, |ctx| {
            // Verify service & context contract for embedded GTK panes.
            assert!(ctx.use_context(&COLOR_SCHEME).is_some());
            assert!(ctx.use_context(&LOCALE).is_some());
            assert!(ctx.use_context(&LAYOUT_DIRECTION).is_some());
            assert!(ctx.use_context(&CONTENT_INSETS).is_some());
            assert!(ctx.use_context(&WINDOW_INSETS).is_some());
            assert!(ctx.use_context(&SHORTCUT_REGISTRY).is_some());
            assert!(use_notifications(ctx).is_none());
            assert!(use_external_apps(ctx).is_none());
            services_ok.set(true);

            let lifecycle = ctx
                .use_context(&APP_LIFECYCLE)
                .expect("APP_LIFECYCLE context");
            let observed_lifecycle = observed_lifecycle.clone();
            ctx.create_effect(move |_, _| {
                observed_lifecycle.borrow_mut().push(lifecycle.read());
            });

            let bounds = ctx
                .use_context(&CONTENT_BOUNDS)
                .expect("CONTENT_BOUNDS context");
            let observed_bounds = observed_bounds.clone();
            let bounds_effect = bounds.clone();
            ctx.create_effect(move |_, _| {
                observed_bounds.set(bounds_effect.read());
            });

            // Background-thread resource waking through the host's GLib MainContext.
            let async_resource = ctx.create_resource((), |()| async move {
                let (tx, rx) = futures::channel::oneshot::channel::<&'static str>();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(20));
                    let _ = tx.send("ready-from-worker");
                });
                rx.await.unwrap_or("cancelled")
            });
            let async_done = async_done.clone();
            ctx.create_effect(move |_, _| {
                if let kale_core::ResourceState::Ready("ready-from-worker") = async_resource.read()
                {
                    async_done.set(true);
                }
            });

            let count = ctx.create_signal(1u32);
            let checked = ctx.create_signal(false);
            let slider_val = ctx.create_signal(10usize);
            external_counter = Some(count.clone());

            let host_clicks_cb = host_clicks.clone();
            let host_toggles_cb = host_toggles.clone();
            let host_slider_cb = host_slider_events.clone();
            let host_presses_cb = host_presses.clone();
            let count_btn = count.clone();
            let count_label = count.clone();
            let bounds_label = bounds.clone();

            ctx.child(
                Flex::new(
                    FlexProps {
                        direction: FlexDirection::Column,
                        gap: FlexUnit::Absolute(8),
                        ..Default::default()
                    }
                    .into_signal(),
                )
                .with_child(move |_| {
                    Label::new(move || {
                        let b = bounds_label.read();
                        format!(
                            "Count={} Mode={}",
                            count_label.read(),
                            if b.width >= 500.0 { "wide" } else { "compact" }
                        )
                    })
                })
                .with_child(move |_| {
                    Button::new("Increment", move || {
                        count_btn.update(count_btn.read() + 1);
                        host_clicks_cb.set(host_clicks_cb.get() + 1);
                    })
                })
                .with_child(move |_| {
                    let checked_cb = checked.clone();
                    Toggle::new(checked, move |value| {
                        checked_cb.update(value);
                        host_toggles_cb.set(host_toggles_cb.get() + 1);
                    })
                })
                .with_child(move |_| {
                    let slider_cb = slider_val.clone();
                    Slider::new(slider_val, (0usize..100usize).into_signal(), move |value| {
                        slider_cb.update(value);
                        host_slider_cb.set(host_slider_cb.get() + 1);
                    })
                })
                .with_child(move |_| {
                    Pressable::new(
                        |_| Label::new("Press target"),
                        move || host_presses_cb.set(host_presses_cb.get() + 1),
                    )
                }),
            );
        });

        assert!(services_ok.get());
        assert!(mounted.is_mounted());
        assert_eq!(child_count(&pane_host_box), 3);
        let counter = external_counter.expect("counter signal");

        // Switch stack to the Kale page and drain GLib main context.
        stack.set_visible_child_name("kale");
        assert!(
            pump_until(Duration::from_secs(2), || {
                observed_bounds.get().width > 0.0 && async_done.get()
            }),
            "CONTENT_BOUNDS and background resource should settle via host GLib MainContext"
        );

        // Verify host -> Kale signal update flows through GLib MainContext.
        counter.update(7u32);
        drain_main_context();
        let mut labels = Vec::new();
        collect_labels(mounted.widget(), &mut labels);
        assert!(
            labels.iter().any(|text| text.starts_with("Count=7 ")),
            "expected updated label in {labels:?}"
        );

        // Verify native interaction inside the Kale pane.
        let old_button = find_button_by_label(mounted.widget(), "Increment")
            .expect("Kale button inside mounted widget");
        let old_switch =
            find_widget::<gtk4::Switch>(mounted.widget()).expect("Kale switch inside pane");
        let old_scale =
            find_widget::<gtk4::Scale>(mounted.widget()).expect("Kale slider inside pane");
        let old_pressable = find_widget::<gtk4::Button>(
            mounted
                .widget()
                .first_child()
                .expect("root flex")
                .last_child()
                .expect("pressable")
                .upcast_ref(),
        )
        .expect("Kale pressable button");

        old_button.emit_clicked();
        old_switch.set_active(true);
        old_scale.set_value(42.0);
        old_pressable.emit_clicked();
        drain_main_context();
        assert_eq!(counter.read(), 8);
        assert_eq!(host_clicks.get(), 1);
        assert_eq!(host_toggles.get(), 1);
        assert_eq!(host_slider_events.get(), 1);
        assert_eq!(host_presses.get(), 1);

        // Verify resizing updates CONTENT_BOUNDS through coalesced idle.
        let initial_width = observed_bounds.get().width;
        let target_width = if initial_width >= 500.0 { 320 } else { 640 };
        window.set_default_size(target_width, 300);
        mounted.widget().allocate(target_width, 240, -1, None);
        assert!(
            pump_until(Duration::from_secs(1), || {
                (observed_bounds.get().width - target_width as f32).abs() < 2.0
            }),
            "CONTENT_BOUNDS should reflect resized width {target_width}, got {:?}",
            observed_bounds.get()
        );

        // Verify lifecycle forwarding (including synchronous flush on Background).
        mounted.set_lifecycle(AppLifecycle::Active);
        drain_main_context();
        mounted.set_lifecycle(AppLifecycle::Background);
        // Synchronous flush: no drain_main_context() required before observing Background.
        assert_eq!(
            observed_lifecycle.borrow().last().copied(),
            Some(AppLifecycle::Background)
        );

        // Switch back to native page: widget stays parented and mounted!
        stack.set_visible_child_name("native");
        drain_main_context();
        assert!(mounted.is_mounted());
        stack.set_visible_child_name("kale");
        drain_main_context();

        // Unmount the Kale pane.
        drop(mounted);
        drain_main_context();

        // Native siblings survive and host stays running.
        assert_eq!(child_count(&pane_host_box), 2);
        assert_eq!(
            pane_host_box.first_child().as_ref(),
            Some(native_before.upcast_ref())
        );
        assert_eq!(
            pane_host_box.last_child().as_ref(),
            Some(native_after.upcast_ref())
        );
        assert!(window.is_visible());
        assert_eq!(app.windows().len(), 1);

        // Old callbacks on retained native widgets MUST stop firing!
        old_button.emit_clicked();
        old_switch.set_active(false);
        old_scale.set_value(80.0);
        old_pressable.emit_clicked();
        counter.update(99u32);
        drain_main_context();
        assert_eq!(host_clicks.get(), 1);
        assert_eq!(host_toggles.get(), 1);
        assert_eq!(host_slider_events.get(), 1);
        assert_eq!(host_presses.get(), 1);

        // Remount a fresh Kale pane into the same container.
        let remount_clicks = Rc::new(Cell::new(0u32));
        let remount_clicks_cb = remount_clicks.clone();
        let remounted = mount_view(&pane_host_box, |ctx| {
            ctx.child(Button::new("Remounted", move || {
                remount_clicks_cb.set(remount_clicks_cb.get() + 1);
            }));
        });
        drain_main_context();
        assert_eq!(child_count(&pane_host_box), 3);
        let new_button =
            find_button_by_label(remounted.widget(), "Remounted").expect("remounted button");
        new_button.emit_clicked();
        drain_main_context();
        assert_eq!(remount_clicks.get(), 1);

        drop(remounted);
        drain_main_context();
        assert_eq!(child_count(&pane_host_box), 2);
        assert!(window.is_visible());
        window.destroy();
        drain_main_context();
    }

    // 2. Parent disappears first (Box dropped before MountedView).
    {
        let clicks = Rc::new(Cell::new(0u32));
        let cleaned = Rc::new(Cell::new(false));
        let parent = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        let clicks_cb = clicks.clone();
        let cleaned_cb = cleaned.clone();
        let mounted = mount_view(&parent, |ctx| {
            ctx.on_cleanup(move || cleaned_cb.set(true));
            ctx.child(Button::new("Orphaned", move || {
                clicks_cb.set(clicks_cb.get() + 1);
            }));
        });
        drain_main_context();
        let retained_button =
            find_button_by_label(mounted.widget(), "Orphaned").expect("button before parent drop");
        assert!(mounted.is_mounted());

        // Drop the parent container BEFORE dropping MountedView.
        drop(parent);
        assert!(!mounted.is_mounted());
        assert!(
            cleaned.get(),
            "cleanup must run immediately when parent disappears"
        );

        // Old callback must already be disconnected; set_lifecycle and Drop are no-ops.
        retained_button.emit_clicked();
        assert_eq!(clicks.get(), 0);
        mounted.set_lifecycle(AppLifecycle::Background);
        drop(mounted);
        drain_main_context();
    }

    // 3. Parent window destroyed before MountedView is dropped.
    {
        let clicks = Rc::new(Cell::new(0u32));
        let cleaned = Rc::new(Cell::new(false));
        let window = gtk4::Window::new();
        let container = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        window.set_child(Some(&container));
        let clicks_cb = clicks.clone();
        let cleaned_cb = cleaned.clone();
        let mounted = mount_view(&container, |ctx| {
            ctx.on_cleanup(move || cleaned_cb.set(true));
            ctx.child(Button::new("WindowChild", move || {
                clicks_cb.set(clicks_cb.get() + 1);
            }));
        });
        let retained_button =
            find_button_by_label(mounted.widget(), "WindowChild").expect("window child button");
        drop(container);
        window.destroy();
        assert!(
            !mounted.is_mounted(),
            "destroy must dispose a pane even while the host retains the window"
        );
        assert!(cleaned.get());
        drop(window);
        drain_main_context();

        assert!(!mounted.is_mounted());
        assert!(cleaned.get());
        retained_button.emit_clicked();
        assert_eq!(clicks.get(), 0);
        drop(mounted);
        drain_main_context();
    }

    // 4. Single-child container (Frame & ScrolledWindow) replaced before MountedView drops.
    {
        let frame = gtk4::Frame::new(None);
        let mounted = mount_view(&frame, |ctx| {
            ctx.child(Label::new("Mounted in Frame"));
        });
        assert!(mounted.is_mounted());
        let replacement = gtk4::Label::new(Some("Native replacement"));
        frame.set_child(Some(&replacement));
        assert!(!mounted.is_mounted());
        drop(mounted);
        assert_eq!(frame.child().as_ref(), Some(replacement.upcast_ref()));

        let scrolled = gtk4::ScrolledWindow::new();
        let mounted = mount_view(&scrolled, |ctx| {
            ctx.child(Label::new("Mounted in ScrolledWindow"));
        });
        assert!(mounted.is_mounted());
        drop(mounted);
        assert!(scrolled.child().is_none());

        let mounted = mount_view(&scrolled, |_| {});
        let viewport = scrolled.child().unwrap();
        let replacement = gtk4::Label::new(Some("New scrolled content"));
        scrolled.set_child(Some(&replacement));
        assert!(
            !mounted.is_mounted(),
            "replacing the implicit viewport must dispose the pane"
        );
        drop(viewport);
        drop(mounted);
        assert!(replacement.parent().is_some());
    }

    // 5. Synchronous disposal from inside a Kale button callback.
    {
        let parent = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        let slot: Rc<RefCell<Option<MountedView>>> = Rc::new(RefCell::new(None));
        let fired = Rc::new(Cell::new(0u32));
        let slot_cb = slot.clone();
        let fired_cb = fired.clone();
        let mounted = mount_view(&parent, |ctx| {
            ctx.child(Button::new("SelfClose", move || {
                slot_cb.borrow_mut().take();
                fired_cb.set(fired_cb.get() + 1);
            }));
        });
        let button = find_button_by_label(mounted.widget(), "SelfClose").expect("SelfClose button");
        *slot.borrow_mut() = Some(mounted);

        button.emit_clicked();
        assert_eq!(fired.get(), 1);
        assert!(parent.first_child().is_none());
        // Second click on the retained button must not fire.
        button.emit_clicked();
        assert_eq!(fired.get(), 1);
    }

    // Retained menu targets must stop dispatching actions after unmount.
    {
        use kale_ui_core::gtk::platform::Gtk;
        use kale_ui_core::widgets::ContextMenu;

        let parent = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        let presses = Rc::new(Cell::new(0));
        let presses_cb = presses.clone();
        let mounted = mount_view(&parent, |ctx| {
            ctx.child(
                ContextMenu::<Gtk>::new(Label::new("Target")).item("Action", move || {
                    presses_cb.set(presses_cb.get() + 1);
                }),
            );
        });
        let target = mounted.widget().first_child().unwrap();
        target.activate_action("ctx.item0", None).unwrap();
        assert_eq!(presses.get(), 1);
        drop(mounted);
        assert!(target.activate_action("ctx.item0", None).is_err());
        assert_eq!(presses.get(), 1);
    }

    // A host can replace the pane while setup is still running.
    {
        let frame = gtk4::Frame::new(None);
        let replacement = gtk4::Label::new(Some("Replacement"));
        let cleaned = Rc::new(Cell::new(false));
        let cleaned_cb = cleaned.clone();
        let mounted = mount_view(&frame, |ctx| {
            ctx.on_cleanup(move || cleaned_cb.set(true));
            frame.set_child(Some(&replacement));
        });
        assert!(!mounted.is_mounted());
        assert!(cleaned.get());
        assert_eq!(frame.child().as_ref(), Some(replacement.upcast_ref()));
    }

    // A lifecycle transition from one pane can flush another pane on the same thread.
    {
        let parent = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        let observed = Rc::new(Cell::new(AppLifecycle::Inactive));
        let observed_cb = observed.clone();
        let first = mount_view(&parent, |ctx| {
            let lifecycle = ctx.use_context(&APP_LIFECYCLE).unwrap();
            ctx.create_effect(move |_, _| observed_cb.set(lifecycle.read()));
        });
        let second = mount_view(&parent, |ctx| {
            let lifecycle = ctx.use_context(&APP_LIFECYCLE).unwrap();
            ctx.create_effect(move |_, _| {
                if lifecycle.read() == AppLifecycle::Background {
                    first.set_lifecycle(AppLifecycle::Background);
                    assert_eq!(observed.get(), AppLifecycle::Background);
                }
            });
        });
        drain_main_context();
        second.set_lifecycle(AppLifecycle::Background);
    }

    // 6. Calling mount_view off the GTK main thread panics cleanly.
    {
        struct DummyContainer;
        impl MountContainer for DummyContainer {
            fn attach_kale_child(&self, _child: &gtk4::Widget) -> Box<dyn FnOnce()> {
                Box::new(|| {})
            }
        }

        let panicked = std::thread::spawn(|| {
            let _ = mount_view(&DummyContainer, |_| {});
        })
        .join()
        .is_err();
        assert!(panicked, "mount_view off the GTK main thread must panic");
    }

    println!("GTK mount_view checks passed");
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn main() {}
