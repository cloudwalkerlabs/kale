use crate::android::bindings::KaleTabView;
use crate::android::callback::{new_callback, release_callback};
use crate::android::{JavaObject, java};
use crate::widgets::{NativeView, TabPlatform, TabView, bind_tabs};
use jni::refs::IntoAuto;
use kale_core::{SetupContext, Signal};

impl TabPlatform for super::platform::Android {
    fn mount_tabs(ctx: &mut SetupContext, tabs: TabView<Self>) {
        let modifier = tabs.view_modifier();
        let edge_to_edge = tabs.edge_to_edge;
        NativeView::from_parts(
            move |ctx| {
                let activity = super::activity(ctx);
                let native = java::with_env_checked("KaleTabView.<init>", |env| {
                    let binding = java::app_binding::<KaleTabView>(env)?;
                    let obj = binding.new(env, activity.as_obj())?.auto();
                    Ok(JavaObject::new(env, &obj))
                });
                let selected = tabs.selected.clone();
                let mut index = 0;
                bind_tabs(
                    ctx,
                    tabs,
                    move |ctx, content| super::window::mount_page(ctx, edge_to_edge, content),
                    |title, page| {
                        let tab_index = index;
                        index += 1;
                        let selected = selected.clone();
                        let callback = new_callback(move || {
                            selected.update_if_changes(tab_index);
                        });
                        java::with_env_checked("KaleTabView.addTab", |env| {
                            let binding = java::app_binding::<KaleTabView>(env)?;
                            let java_title = env.new_string(title)?.auto();
                            binding.bind(env, native.as_obj())?.addTab(
                                env,
                                &java_title,
                                page.as_obj(),
                                callback.as_obj(),
                            )
                        });
                        ctx.on_cleanup(move || release_callback(&callback));
                    },
                    {
                        let native = native.clone();
                        move |index| {
                            java::with_env_checked("KaleTabView.selectTab", |env| {
                                let binding = java::app_binding::<KaleTabView>(env)?;
                                binding
                                    .bind(env, native.as_obj())?
                                    .selectTab(env, index as i32)
                            });
                        }
                    },
                );
                if let Some(scheme_override) =
                    ctx.use_context(&super::window::COLOR_SCHEME_OVERRIDE)
                {
                    let native_for_theme = native.clone();
                    ctx.create_effect(move |_, _| {
                        let mode = super::window::override_mode_int(scheme_override.read());
                        java::with_env_checked("KaleTabView.applyColorSchemeOverride", |env| {
                            let binding = java::app_binding::<KaleTabView>(env)?;
                            binding
                                .bind(env, native_for_theme.as_obj())?
                                .applyColorSchemeOverride(env, mode)
                        });
                    });
                }
                native
            },
            |view: JavaObject| view,
            |_, _| {},
            modifier,
            &super::VIEW_REGISTRY_KEY,
        )
        .setup_in_component(ctx);
    }
}
