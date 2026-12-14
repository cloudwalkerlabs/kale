use crate::android::JavaObject;
use crate::android::callback::new_callback;
use crate::android::java::{check, keep_app_class};
use crate::widgets::scroll_view::host_content;
use crate::widgets::{self, NativeView};
use jni::JNIEnv;
use jni::objects::{JObject, JValue};
use reactive_core::{Component, SetupContext, Signal};

#[derive(Clone)]
pub struct PressableView(JavaObject);

pub type Pressable = NativeView<JavaObject, PressableView>;

const CLASS: &str = "io/cloudwalkerlabs/reactive/ReactivePressable";
const CLICK: &str = "setOnClickListener";
const CLICK_SIG: &str = "(Landroid/view/View$OnClickListener;)V";

pub(crate) fn register_class(env: &mut JNIEnv) {
    let class = env.find_class(CLASS);
    let class = check(env, class, CLASS);
    keep_app_class(env, CLASS, &class);
}

impl widgets::Pressable for Pressable {
    fn new<C: Component + 'static>(
        content: impl FnOnce(&mut SetupContext) -> C + 'static,
        on_press: impl Fn() + 'static,
    ) -> Self {
        NativeView::from_parts(
            move |ctx| {
                let button = super::new_view(ctx, CLASS);
                let listener = new_callback(on_press);
                button.call_void(CLICK, CLICK_SIG, &[JValue::Object(listener.as_obj())]);
                let cleanup = button.clone();
                ctx.on_cleanup(move || {
                    cleanup.call_void(CLICK, CLICK_SIG, &[JValue::Object(&JObject::null())]);
                    listener.call_void("release", "()V", &[]);
                });
                host_content::<super::platform::Android, C>(ctx, content, |child| {
                    button.call_void(
                        "addView",
                        "(Landroid/view/View;)V",
                        &[JValue::Object(child.as_obj())],
                    );
                });
                PressableView(button)
            },
            |view| view.0,
            |_, _| {},
            Default::default(),
            &super::VIEW_REGISTRY_KEY,
        )
    }

    fn enabled(self, enabled: impl Signal<Value = bool> + 'static) -> Self {
        self.bind_keyed("enabled", |view, ctx| {
            crate::Prop::<Self, _, _>::new(|button: &PressableView, enabled: bool| {
                let value = [JValue::Bool(enabled.into())];
                button.0.call_void("setEnabled", "(Z)V", &value);
                button.0.call_void("setFocusable", "(Z)V", &value);
            })
            .bind_if_changed(ctx, view, enabled);
        })
    }

    fn selected(self, selected: impl Signal<Value = bool> + 'static) -> Self {
        self.bind_keyed("selected", |view, ctx| {
            crate::Prop::<Self, _, _>::new(|button: &PressableView, selected: bool| {
                button
                    .0
                    .call_void("setSelected", "(Z)V", &[JValue::Bool(selected.into())]);
            })
            .bind_if_changed(ctx, view, selected);
        })
    }
}
