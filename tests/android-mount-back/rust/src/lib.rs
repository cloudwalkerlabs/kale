#[cfg(target_os = "android")]
mod android_host {
    use jni::EnvUnowned;
    use jni::objects::JObject;
    use jni::sys::{JavaVM, jboolean, jint, jlong};
    use kale::platform::android::{
        ContentFrame, JavaObject, MountedView, mount_view, on_load_with_state,
        register_scoped_back_handler,
    };
    use kale::prelude::*;
    use std::ffi::c_void;
    use std::rc::Rc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static PRIMARY_ROOT_PROBES: AtomicUsize = AtomicUsize::new(0);
    static PRIMARY_NESTED_HANDLED: AtomicUsize = AtomicUsize::new(0);
    static PRIMARY_HANDLER_DROPS: AtomicUsize = AtomicUsize::new(0);

    static SECONDARY_HANDLED: AtomicUsize = AtomicUsize::new(0);
    static SECONDARY_DECLINED: AtomicUsize = AtomicUsize::new(0);
    static SECONDARY_HANDLER_DROPS: AtomicUsize = AtomicUsize::new(0);

    struct DropCounter(&'static AtomicUsize);

    impl Drop for DropCounter {
        fn drop(&mut self) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum PrimaryRoute {
        Root,
        Detail,
    }

    /// Custom `JNI_OnLoad` that initializes Kale's runtime alongside this
    /// host's own JNI entry points (coordinating with #140).
    #[unsafe(no_mangle)]
    pub unsafe extern "system" fn JNI_OnLoad(vm: *mut JavaVM, _reserved: *mut c_void) -> jint {
        unsafe { on_load_with_state(vm, |_| {}, |_| {}) }
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_io_cloudwalkerlabs_kale_mountback_HostActivity_nativeResetCounters(
        _env: EnvUnowned,
        _activity: JObject,
    ) {
        PRIMARY_ROOT_PROBES.store(0, Ordering::SeqCst);
        PRIMARY_NESTED_HANDLED.store(0, Ordering::SeqCst);
        PRIMARY_HANDLER_DROPS.store(0, Ordering::SeqCst);
        SECONDARY_HANDLED.store(0, Ordering::SeqCst);
        SECONDARY_DECLINED.store(0, Ordering::SeqCst);
        SECONDARY_HANDLER_DROPS.store(0, Ordering::SeqCst);
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_io_cloudwalkerlabs_kale_mountback_HostActivity_nativePrimaryDropCount(
        _env: EnvUnowned,
        _activity: JObject,
    ) -> jint {
        PRIMARY_HANDLER_DROPS.load(Ordering::SeqCst) as jint
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_io_cloudwalkerlabs_kale_mountback_HostActivity_nativeSecondaryDropCount(
        _env: EnvUnowned,
        _activity: JObject,
    ) -> jint {
        SECONDARY_HANDLER_DROPS.load(Ordering::SeqCst) as jint
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_io_cloudwalkerlabs_kale_mountback_HostActivity_nativePrimaryProbeCount(
        _env: EnvUnowned,
        _activity: JObject,
    ) -> jint {
        PRIMARY_ROOT_PROBES.load(Ordering::SeqCst) as jint
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_io_cloudwalkerlabs_kale_mountback_HostActivity_nativeMountPrimary(
        mut env: EnvUnowned,
        activity: JObject,
        container: JObject,
    ) -> jlong {
        let Some((activity_obj, frame_obj)) = env
            .with_env(|env| -> jni::errors::Result<_> {
                Ok(Some((
                    JavaObject::new(env, &activity),
                    JavaObject::new(env, &container),
                )))
            })
            .resolve::<jni::errors::ThrowRuntimeExAndDefault>()
        else {
            return 0;
        };
        let mounted = mount_view(activity_obj, ContentFrame(frame_obj), setup_primary);
        Box::into_raw(Box::new(mounted)) as jlong
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_io_cloudwalkerlabs_kale_mountback_HostActivity_nativeMountSecondary(
        mut env: EnvUnowned,
        activity: JObject,
        container: JObject,
    ) -> jlong {
        let Some((activity_obj, frame_obj)) = env
            .with_env(|env| -> jni::errors::Result<_> {
                Ok(Some((
                    JavaObject::new(env, &activity),
                    JavaObject::new(env, &container),
                )))
            })
            .resolve::<jni::errors::ThrowRuntimeExAndDefault>()
        else {
            return 0;
        };
        let mounted = mount_view(activity_obj, ContentFrame(frame_obj), setup_secondary);
        Box::into_raw(Box::new(mounted)) as jlong
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_io_cloudwalkerlabs_kale_mountback_HostActivity_nativeDispatchBack(
        _env: EnvUnowned,
        _activity: JObject,
        handle: jlong,
    ) -> jboolean {
        if handle == 0 {
            return false;
        }
        let mounted = unsafe { &*(handle as *const MountedView) };
        mounted.dispatch_back()
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_io_cloudwalkerlabs_kale_mountback_HostActivity_nativeUnmount(
        _env: EnvUnowned,
        _activity: JObject,
        handle: jlong,
    ) {
        if handle != 0 {
            unsafe {
                drop(Box::from_raw(handle as *mut MountedView));
            }
        }
    }

    fn setup_primary(ctx: &mut SetupContext) {
        let drawer_open = ctx.create_signal(false);
        let nav = NavStack::new(ctx, PrimaryRoute::Root);
        let nested_open = ctx.create_signal(false);
        let probe_ticks = ctx.create_signal(0usize);
        let nested_handled = ctx.create_signal(PRIMARY_NESTED_HANDLED.load(Ordering::SeqCst));

        // Mount-root declining probe: counts how many times Back falls all the
        // way through this mount, and tracks handler cleanup when the mount is
        // disposed or remounted.
        {
            let guard = DropCounter(&PRIMARY_HANDLER_DROPS);
            let probe_ticks = probe_ticks.clone();
            register_scoped_back_handler(ctx, move || {
                let _keep = &guard;
                let total = PRIMARY_ROOT_PROBES.fetch_add(1, Ordering::SeqCst) + 1;
                probe_ticks.update(total);
                false
            });
        }

        let drawer = NavigationDrawer::new(
            drawer_open.clone(),
            {
                let drawer_open = drawer_open.clone();
                move |ctx: &mut SetupContext| {
                    let close = drawer_open.clone();
                    ctx.child(
                        Flex::new(
                            FlexProps {
                                direction: FlexDirection::Column,
                                gap: FlexUnit::Absolute(8),
                                ..Default::default()
                            }
                            .into_signal(),
                        )
                        .modifier(Modifier::new().paddings(EdgeInsets::all(12)))
                        .surface_style(
                            SurfaceStyle {
                                background: Some(Color::Background),
                                ..Default::default()
                            }
                            .into_signal(),
                        )
                        .with_child(|_| Label::new("Primary Drawer Open"))
                        .with_child(move |_| {
                            Button::new("Close Drawer", move || close.update_if_changes(false))
                        }),
                    );
                }
            },
            move |ctx: &mut SetupContext| {
                let stack = NavigationStack::new(nav.clone(), {
                    let drawer_open = drawer_open.clone();
                    let nav = nav.clone();
                    let nested_open = nested_open.clone();
                    let probe_ticks = probe_ticks.clone();
                    let nested_handled = nested_handled.clone();
                    move |route: Rc<PrimaryRoute>| match *route {
                        PrimaryRoute::Root => {
                            let drawer_open = drawer_open.clone();
                            let nav = nav.clone();
                            let probe_ticks = probe_ticks.clone();
                            let nested_handled = nested_handled.clone();
                            Box::new(move |ctx: &mut SetupContext| {
                                let status_drawer = drawer_open.clone();
                                let status_probes = probe_ticks.clone();
                                let status_nested = nested_handled.clone();
                                let open_drawer = drawer_open.clone();
                                let push_nav = nav.clone();
                                ctx.child(
                                    Flex::new(
                                        FlexProps {
                                            direction: FlexDirection::Column,
                                            gap: FlexUnit::Absolute(6),
                                            ..Default::default()
                                        }
                                        .into_signal(),
                                    )
                                    .modifier(Modifier::new().paddings(EdgeInsets::all(8)))
                                    .with_child(move |_| {
                                        Label::new(move || {
                                            let d = if status_drawer.read() { "open" } else { "closed" };
                                            let probes = status_probes.read();
                                            let nh = status_nested.read();
                                            format!("Primary Root | drawer={d} | nestedBack={nh} | probes={probes}")
                                        })
                                    })
                                    .with_child(move |_| {
                                        Flex::new(
                                            FlexProps {
                                                direction: FlexDirection::Row,
                                                gap: FlexUnit::Absolute(8),
                                                ..Default::default()
                                            }
                                            .into_signal(),
                                        )
                                        .with_child(move |_| {
                                            Button::new("Open Drawer", move || {
                                                open_drawer.update_if_changes(true);
                                            })
                                        })
                                        .with_child(move |_| {
                                            Button::new("Push Detail", move || {
                                                push_nav.push(PrimaryRoute::Detail);
                                            })
                                        })
                                    }),
                                );
                            })
                        }
                        PrimaryRoute::Detail => {
                            let drawer_open = drawer_open.clone();
                            let nested_open = nested_open.clone();
                            let nested_handled = nested_handled.clone();
                            Box::new(move |ctx: &mut SetupContext| {
                                let status_drawer = drawer_open.clone();
                                let status_nested_open = nested_open.clone();
                                let status_nested_handled = nested_handled.clone();
                                let open_drawer = drawer_open.clone();
                                let toggle_nested = nested_open.clone();
                                let show_cond = nested_open.clone();
                                let show_close = nested_open.clone();
                                let show_handled = nested_handled.clone();
                                ctx.child(
                                    Flex::new(
                                        FlexProps {
                                            direction: FlexDirection::Column,
                                            gap: FlexUnit::Absolute(6),
                                            ..Default::default()
                                        }
                                        .into_signal(),
                                    )
                                    .modifier(Modifier::new().paddings(EdgeInsets::all(8)))
                                    .with_child(move |_| {
                                        Label::new(move || {
                                            let d = if status_drawer.read() { "open" } else { "closed" };
                                            let n = if status_nested_open.read() { "on" } else { "off" };
                                            let nh = status_nested_handled.read();
                                            format!("Primary Detail | drawer={d} | nested={n} | nestedBack={nh}")
                                        })
                                    })
                                    .with_child(move |_| {
                                        Flex::new(
                                            FlexProps {
                                                direction: FlexDirection::Row,
                                                gap: FlexUnit::Absolute(8),
                                                ..Default::default()
                                            }
                                            .into_signal(),
                                        )
                                        .with_child(move |_| {
                                            Button::new("Open Drawer", move || {
                                                open_drawer.update_if_changes(true);
                                            })
                                        })
                                        .with_child(move |_| {
                                            Button::new("Toggle Nested", move || {
                                                toggle_nested.update(!toggle_nested.read());
                                            })
                                        })
                                    })
                                    .with_child(move |_| {
                                        Show::new(
                                            move || show_cond.read(),
                                            move || {
                                                let close = show_close.clone();
                                                let handled = show_handled.clone();
                                                Box::new(move |nested_ctx: &mut SetupContext| {
                                                    let guard = DropCounter(&PRIMARY_HANDLER_DROPS);
                                                    register_scoped_back_handler(nested_ctx, move || {
                                                        let _keep = &guard;
                                                        let total = PRIMARY_NESTED_HANDLED
                                                            .fetch_add(1, Ordering::SeqCst)
                                                            + 1;
                                                        handled.update(total);
                                                        close.update_if_changes(false);
                                                        true
                                                    });
                                                    nested_ctx.child(Label::new("Nested Screen Active"));
                                                })
                                            },
                                            || Box::new(Label::new("Nested Screen Closed")),
                                        )
                                    }),
                                );
                            })
                        }
                    }
                })
                .title(|route| match route {
                    PrimaryRoute::Root => "Primary Root".to_string(),
                    PrimaryRoute::Detail => "Primary Detail".to_string(),
                })
                .edge_to_edge(true);
                ctx.child(stack);
            },
        )
        .drawer_width(220.0);

        ctx.child(drawer);
    }

    fn setup_secondary(ctx: &mut SetupContext) {
        let step = ctx.create_signal(2u32);
        let handled = ctx.create_signal(SECONDARY_HANDLED.load(Ordering::SeqCst));
        let declined = ctx.create_signal(SECONDARY_DECLINED.load(Ordering::SeqCst));

        {
            let step = step.clone();
            let handled = handled.clone();
            let declined = declined.clone();
            let guard = DropCounter(&SECONDARY_HANDLER_DROPS);
            register_scoped_back_handler(ctx, move || {
                let _keep = &guard;
                let current = step.read();
                if current > 0 {
                    step.update(current - 1);
                    let total = SECONDARY_HANDLED.fetch_add(1, Ordering::SeqCst) + 1;
                    handled.update(total);
                    true
                } else {
                    let total = SECONDARY_DECLINED.fetch_add(1, Ordering::SeqCst) + 1;
                    declined.update(total);
                    false
                }
            });
        }

        let reset_step = step.clone();
        ctx.child(
            Flex::new(
                FlexProps {
                    direction: FlexDirection::Column,
                    gap: FlexUnit::Absolute(6),
                    ..Default::default()
                }
                .into_signal(),
            )
            .modifier(Modifier::new().paddings(EdgeInsets::all(8)))
            .with_child(move |_| {
                Label::new(move || {
                    format!(
                        "Secondary | step={} | handled={} | declined={}",
                        step.read(),
                        handled.read(),
                        declined.read()
                    )
                })
            })
            .with_child(move |_| Button::new("Reset Secondary", move || reset_step.update(2u32))),
        );
    }
}
