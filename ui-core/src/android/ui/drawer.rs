use crate::android::callback::new_callback;
use crate::android::{JavaObject, java};
use crate::widgets::{DrawerPlatform, NativeView, NavigationDrawer, mount_drawer_panes};
use jni::JNIEnv;
use jni::objects::JValue;
use reactive_core::{SetupContext, Signal};

const CLASS: &str = "io/cloudwalkerlabs/reactive/ReactiveDrawerLayout";

pub(crate) fn register_class(env: &mut JNIEnv) {
    crate::android::app::register(env, CLASS, &[]);
}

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

                let layout = java::call_static_object(
                    CLASS,
                    "create",
                    "(Landroid/app/Activity;Landroid/view/View;Landroid/view/View;FLio/cloudwalkerlabs/reactive/NativeCallback;Lio/cloudwalkerlabs/reactive/NativeCallback;)Lio/cloudwalkerlabs/reactive/ReactiveDrawerLayout;",
                    &[
                        JValue::Object(activity.as_obj()),
                        JValue::Object(content_view.as_obj()),
                        JValue::Object(drawer_view.as_obj()),
                        JValue::Float(drawer_width),
                        JValue::Object(on_opened.as_obj()),
                        JValue::Object(on_closed.as_obj()),
                    ],
                )
                .expect("ReactiveDrawerLayout.create returned null");

                // Register with modal Back priority so an open drawer on the
                // visible screen closes before any NavigationStack pops,
                // including stacks mounted later inside pushed routes. Gate on
                // View.isShown() so a hidden drawer in an inactive TabView tab
                // never intercepts Back for the active tab.
                {
                    let layout = layout.clone();
                    let open = open.clone();
                    crate::android::app::register_modal_back_handler(ctx, move || {
                        let shown = layout.call("isShown", "()Z", &[]).z().unwrap_or(false);
                        if !shown {
                            return false;
                        }
                        let is_open =
                            open.read() || layout.call("isOpen", "()Z", &[]).z().unwrap_or(false);
                        if is_open {
                            layout.call_void("setDrawerOpen", "(Z)V", &[JValue::Bool(0)]);
                            open.update_if_changes(false);
                            true
                        } else {
                            false
                        }
                    });
                }

                {
                    let layout = layout.clone();
                    let open = open.clone();
                    ctx.create_effect(move |_, _| {
                        let should_open = open.read();
                        layout.call_void(
                            "setDrawerOpen",
                            "(Z)V",
                            &[JValue::Bool(u8::from(should_open))],
                        );
                    });
                }

                {
                    let layout = layout.clone();
                    ctx.on_cleanup(move || {
                        layout.call_void("release", "()V", &[]);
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
