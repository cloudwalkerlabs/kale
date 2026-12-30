use crate::android::JavaObject;
use crate::android::bindings::KalePicker;
use crate::android::callback::{new_callback, release_callback};
use crate::android::java::{self, with_env_checked};
use crate::widgets::{self, NativeView};
use jni::objects::JObject;
use jni::refs::IntoAuto;
use kale_core::Signal;

#[derive(Clone)]
pub struct PickerButton(JavaObject);

pub type Picker = NativeView<JavaObject, PickerButton>;

impl widgets::Picker for Picker {
    fn new(
        options: impl Signal<Value = Vec<String>> + 'static,
        selected: impl Signal<Value = Option<usize>> + 'static,
        on_select: impl Fn(usize) + 'static,
    ) -> Self {
        NativeView::from_parts(
            move |ctx| {
                let activity = super::activity(ctx);
                let view = with_env_checked("KalePicker.<init>", |env| {
                    let binding = java::app_binding::<KalePicker>(env)?;
                    let obj = binding.new(env, activity.as_obj())?.auto();
                    Ok(JavaObject::new(env, &obj))
                });
                let callback = new_callback({
                    let view = view.clone();
                    move || {
                        let index = with_env_checked("KalePicker.getSelectedIndex", |env| {
                            let binding = java::app_binding::<KalePicker>(env)?;
                            binding.bind(env, view.as_obj())?.getSelectedIndex(env)
                        });
                        if let Ok(index) = usize::try_from(index) {
                            on_select(index);
                        }
                    }
                });
                with_env_checked("KalePicker.setCallback", |env| {
                    let binding = java::app_binding::<KalePicker>(env)?;
                    binding
                        .bind(env, view.as_obj())?
                        .setCallback(env, callback.as_obj())
                });
                let cleanup = view.clone();
                ctx.on_cleanup(move || {
                    with_env_checked("KalePicker.setCallback", |env| {
                        let binding = java::app_binding::<KalePicker>(env)?;
                        binding
                            .bind(env, cleanup.as_obj())?
                            .setCallback(env, &JObject::null())
                    });
                    release_callback(&callback);
                });
                let current = view.clone();
                ctx.create_effect(move |_, previous: Option<Vec<String>>| {
                    let options = options.read();
                    let index = selected.read().filter(|&index| index < options.len());
                    if previous.as_ref() != Some(&options) {
                        apply_options(&current, &options);
                    }
                    with_env_checked("KalePicker.setSelectedIndex", |env| {
                        let binding = java::app_binding::<KalePicker>(env)?;
                        binding.bind(env, current.as_obj())?.setSelectedIndex(
                            env,
                            index
                                .and_then(|value| i32::try_from(value).ok())
                                .unwrap_or(-1),
                        )
                    });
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
    with_env_checked("KalePicker.setOptions", |env| {
        let list = env
            .new_object_array(
                i32::try_from(options.len()).expect("too many Picker options"),
                jni::jni_str!("java/lang/String"),
                JObject::null(),
            )?
            .auto();
        for (index, title) in options.iter().enumerate() {
            let title = env.new_string(title)?.auto();
            list.set_element(env, index, &*title)?;
        }
        let binding = java::app_binding::<KalePicker>(env)?;
        binding.bind(env, view.as_obj())?.setOptions(env, &list)
    });
}
