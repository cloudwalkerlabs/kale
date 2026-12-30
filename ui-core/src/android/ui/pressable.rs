use crate::android::JavaObject;
use crate::android::bindings::{KalePressable, View, ViewGroup};
use crate::android::callback::{new_callback, release_callback};
use crate::android::java::{self, with_env_checked};
use crate::widgets::scroll_view::host_content;
use crate::widgets::{self, NativePressable, NativeView};
use jni::objects::{JObject, JValue};
use jni::refs::IntoAuto;
use kale_core::{Component, SetupContext, Signal};

#[derive(Clone)]
pub struct PressableView(JavaObject);

pub type Pressable = NativePressable<JavaObject, PressableView>;

const CLICK: &str = "setOnClickListener";
const CLICK_SIG: &str = "(Landroid/view/View$OnClickListener;)V";

impl widgets::Pressable for Pressable {
    fn new<C: Component + 'static>(
        content: impl FnOnce(&mut SetupContext) -> C + 'static,
        on_press: impl Fn() + 'static,
    ) -> Self {
        NativePressable::with_handler(on_press, |on_press| {
            NativeView::from_parts(
                move |ctx| {
                    let activity = super::activity(ctx);
                    let button = with_env_checked("KalePressable.<init>", |env| {
                        let binding = java::app_binding::<KalePressable>(env)?;
                        let obj = binding.new(env, activity.as_obj())?.auto();
                        Ok(JavaObject::new(env, &obj))
                    });
                    let listener = new_callback(on_press);
                    button.call_void(CLICK, CLICK_SIG, &[JValue::Object(listener.as_obj())]);
                    let cleanup = button.clone();
                    ctx.on_cleanup(move || {
                        cleanup.call_void(CLICK, CLICK_SIG, &[JValue::Object(&JObject::null())]);
                        release_callback(&listener);
                    });
                    host_content::<super::platform::Android, C>(ctx, content, |child| {
                        with_env_checked("ViewGroup.addView", |env| {
                            let group_b = java::system_binding::<ViewGroup>(env)?;
                            group_b
                                .bind(env, button.as_obj())?
                                .addView(env, child.as_obj())
                        });
                    });
                    PressableView(button)
                },
                |view| view.0,
                |_, _| {},
                Default::default(),
                &super::VIEW_REGISTRY_KEY,
            )
        })
    }

    fn enabled(self, enabled: impl Signal<Value = bool> + 'static) -> Self {
        self.bind_enabled(enabled, |button, enabled| {
            with_env_checked("View.setEnabled", |env| {
                let view_b = java::system_binding::<View>(env)?;
                view_b
                    .bind(env, button.0.as_obj())?
                    .setEnabled(env, enabled)
            });
        })
    }

    fn selected(self, selected: impl Signal<Value = bool> + 'static) -> Self {
        self.bind_state("selected", selected, |button, selected| {
            with_env_checked("View.setSelected", |env| {
                let view_b = java::system_binding::<View>(env)?;
                view_b
                    .bind(env, button.0.as_obj())?
                    .setSelected(env, selected)
            });
        })
    }
}
