use crate::android::java::{check, keep_app_class, with_env};
use crate::android::{JavaObject, callback::new_callback};
use crate::widgets::{self, NativeView};
use jni::Env;
use jni::objects::{JObject, JValue};
use reactive_core::Signal;

#[derive(Clone)]
pub struct PickerButton(JavaObject);

pub type Picker = NativeView<JavaObject, PickerButton>;

const CLASS: &str = "io/cloudwalkerlabs/reactive/ReactivePicker";
const SET_CALLBACK: &str = "(Lio/cloudwalkerlabs/reactive/NativeCallback;)V";

pub(crate) fn register_class(env: &mut Env) {
    let class = env.find_class(jni::strings::JNIString::new(CLASS));
    let class = check(env, class, CLASS);
    keep_app_class(env, CLASS, &class);
}

impl widgets::Picker for Picker {
    fn new(
        options: impl Signal<Value = Vec<String>> + 'static,
        selected: impl Signal<Value = Option<usize>> + 'static,
        on_select: impl Fn(usize) + 'static,
    ) -> Self {
        NativeView::from_parts(
            move |ctx| {
                let view = super::new_view(ctx, CLASS);
                let callback = new_callback({
                    let view = view.clone();
                    move || {
                        if let Ok(index) = usize::try_from(view.call_int("getSelectedIndex")) {
                            on_select(index);
                        }
                    }
                });
                view.call_void(
                    "setCallback",
                    SET_CALLBACK,
                    &[JValue::Object(callback.as_obj())],
                );
                let cleanup = view.clone();
                ctx.on_cleanup(move || {
                    cleanup.call_void(
                        "setCallback",
                        SET_CALLBACK,
                        &[JValue::Object(&JObject::null())],
                    );
                    callback.call_void("release", "()V", &[]);
                });
                let current = view.clone();
                ctx.create_effect(move |_, previous: Option<Vec<String>>| {
                    let options = options.read();
                    let index = selected.read().filter(|&index| index < options.len());
                    if previous.as_ref() != Some(&options) {
                        apply_options(&current, &options);
                    }
                    current.call_void(
                        "setSelectedIndex",
                        "(I)V",
                        &[JValue::Int(
                            index
                                .and_then(|value| i32::try_from(value).ok())
                                .unwrap_or(-1),
                        )],
                    );
                    options
                });
                PickerButton(view)
            },
            |view| view.0,
            |_, _| {},
            Default::default(),
            &super::VIEW_REGISTRY_KEY,
        )
    }
}

fn apply_options(view: &JavaObject, options: &[String]) {
    with_env(|env| {
        let list = env.new_object_array(
            i32::try_from(options.len()).expect("too many Picker options"),
            jni::jni_str!("java/lang/String"),
            JObject::null(),
        );
        let list = check(env, list, "picker option array");
        for (index, title) in options.iter().enumerate() {
            let title = env.new_string(title);
            let title = check(env, title, "picker option");
            check(
                env,
                list.set_element(env, index, &title),
                "set picker option",
            );
            env.delete_local_ref(title);
        }
        view.call_void(
            "setOptions",
            "([Ljava/lang/String;)V",
            &[JValue::Object(&list)],
        );
        env.delete_local_ref(list);
    })
}
