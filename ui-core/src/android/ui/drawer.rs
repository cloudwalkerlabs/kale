use crate::android::bindings::{KaleDrawerLayout, View};
use crate::android::callback::new_callback;
use crate::android::{JavaObject, java};
use crate::widgets::{DrawerPlatform, NativeView, NavigationDrawer, mount_drawer_panes};
use kale_core::{SetupContext, Signal};

impl DrawerPlatform for super::platform::Android {
    fn mount_drawer(ctx: &mut SetupContext, drawer: NavigationDrawer<Self>) {
        let activity = super::activity(ctx);
        let modifier = drawer.view_modifier();
        let open = drawer.open;
        let drawer_width = drawer.drawer_width;
        let content = drawer.content;
        let drawer_content = drawer.drawer;

        NativeView::from_parts(
            move |ctx| {
                // Mount `content` before registering our back handler so any nested
                // `NavigationStack` registers its back handler first; our handler
                // is pushed after it and runs first on Back.
                let (content_host, drawer_host) =
                    mount_drawer_panes::<Self>(ctx, content, drawer_content);
                let content_view = content_host
                    .view()
                    .expect("drawer content Flex must register a root view");
                let drawer_view = drawer_host
                    .view()
                    .expect("drawer pane Flex must register a root view");

                let open_on_open = open.clone();
                let on_opened = new_callback(move || {
                    open_on_open.update_if_changes(true);
                });
                let open_on_close = open.clone();
                let on_closed = new_callback(move || {
                    open_on_close.update_if_changes(false);
                });

                let layout = java::with_env_checked("KaleDrawerLayout.create", |env| {
                    let binding = java::app_binding::<KaleDrawerLayout>(env)?;
                    Ok(binding
                        .create(
                            env,
                            activity.as_obj(),
                            content_view.as_obj(),
                            drawer_view.as_obj(),
                            drawer_width,
                            on_opened.as_obj(),
                            on_closed.as_obj(),
                        )?
                        .and_then(|obj| JavaObject::from_local(env, obj))
                        .expect("KaleDrawerLayout.create returned null"))
                });

                // Register with modal Back priority so an open drawer on the
                // visible screen closes before any NavigationStack pops,
                // including stacks mounted later inside pushed routes. Gate on
                // View.isShown() so a hidden drawer in an inactive TabView tab
                // never intercepts Back for the active tab.
                {
                    let layout = layout.clone();
                    let open = open.clone();
                    crate::android::app::register_modal_back_handler(ctx, move || {
                        java::with_env_checked("KaleDrawerLayout.back", |env| {
                            let view_b = java::system_binding::<View>(env)?;
                            if !view_b.bind(env, layout.as_obj())?.isShown(env)? {
                                return Ok(false);
                            }
                            let drawer_b = java::app_binding::<KaleDrawerLayout>(env)?;
                            let drawer_ref = drawer_b.bind(env, layout.as_obj())?;
                            let is_open = open.read() || drawer_ref.isOpen(env)?;
                            if is_open {
                                drawer_ref.setDrawerOpen(env, false)?;
                                open.update_if_changes(false);
                                Ok(true)
                            } else {
                                Ok(false)
                            }
                        })
                    });
                }

                {
                    let layout = layout.clone();
                    let open = open.clone();
                    ctx.create_effect(move |_, _| {
                        let should_open = open.read();
                        java::with_env_checked("KaleDrawerLayout.setDrawerOpen", |env| {
                            let drawer_b = java::app_binding::<KaleDrawerLayout>(env)?;
                            drawer_b
                                .bind(env, layout.as_obj())?
                                .setDrawerOpen(env, should_open)
                        });
                    });
                }

                {
                    let layout = layout.clone();
                    ctx.on_cleanup(move || {
                        java::with_env_checked("KaleDrawerLayout.release", |env| {
                            let drawer_b = java::app_binding::<KaleDrawerLayout>(env)?;
                            drawer_b.bind(env, layout.as_obj())?.release(env)
                        });
                        drop(drawer_host);
                        drop(content_host);
                    });
                }

                layout
            },
            |view: JavaObject| view,
            |_, _| {},
            modifier,
            &super::VIEW_REGISTRY_KEY,
        )
        .setup_in_component(ctx);
    }
}
