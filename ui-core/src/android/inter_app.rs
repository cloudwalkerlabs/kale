use super::{app, java};
use crate::inter_app::*;
use jni::objects::{JClass, JObject, JString, JValue};
use jni::strings::JNIString;
use jni::{Env, EnvUnowned};
use kale_core::SetupContext;
use std::cell::{OnceCell, RefCell};
use std::ffi::c_void;

pub(crate) const CLASS: &str = "io/cloudwalkerlabs/kale/KaleInterApp";

thread_local! {
    // Launch intents can arrive before nativeCreate builds the app root.
    static EVENTS: RefCell<Option<ActivationEvents>> = const { RefCell::new(None) };
    static SENDER: OnceCell<ActivationSender> = const { OnceCell::new() };
}

pub(crate) fn register(env: &mut Env) {
    // Older Android support libraries can still run apps without KaleInterApp.
    if env.find_class(JNIString::new(CLASS)).is_err() {
        let _ = env.exception_clear();
        return;
    }
    app::register(
        env,
        CLASS,
        &[(
            "nativeOpenUrl",
            "(Ljava/lang/String;)V",
            open_url as *mut c_void,
        )],
    );
}

extern "system" fn open_url(_: EnvUnowned, _: JClass, url: JString) {
    java::with_env(|env| {
        if let Ok(url) = url.try_to_string(env) {
            sender().open_url(url);
        }
    });
}

fn sender() -> ActivationSender {
    SENDER.with(|slot| {
        slot.get_or_init(|| {
            let events = ActivationEvents::new();
            let sender = events.sender.clone();
            EVENTS.with(|slot| slot.replace(Some(events)));
            sender
        })
        .clone()
    })
}

pub(crate) fn install(ctx: &SetupContext) {
    sender();
    let events = EVENTS.with(|slot| slot.take().unwrap());
    ExternalApps::install(ctx, Android, events);
}

pub(crate) fn active_activity() -> Option<super::JavaObject> {
    if java::app_class(CLASS).is_none() {
        return None;
    }
    java::call_static_object(CLASS, "activeActivity", "()Landroid/app/Activity;", &[])
}

struct Android;

impl Backend for Android {
    fn open_url(&self, url: String) -> Task<bool> {
        Box::pin(async move {
            if java::app_class(CLASS).is_none() {
                return Err(InterAppError::Unavailable);
            }
            java::with_env(|env| {
                let url = env.new_string(url).map_err(native)?;
                let res = java::static_method(
                    env,
                    CLASS,
                    "openUrl",
                    "(Ljava/lang/String;)I",
                    &[JValue::Object(&url)],
                );
                let code = java::clear_exception(env, res)
                    .and_then(|value| value.i())
                    .map_err(native)?;
                match code {
                    1 => Ok(true),
                    0 => Ok(false),
                    _ => Err(InterAppError::Unavailable),
                }
            })
        })
    }

    fn share(&self, content: ShareContent) -> Task<ShareOutcome> {
        Box::pin(async move {
            if java::app_class(CLASS).is_none() {
                return Err(InterAppError::Unavailable);
            }
            let text = content.combined_text();
            let title = content.title;
            java::with_env(|env| {
                let title_obj = match title {
                    Some(title) => env.new_string(title).map_err(native)?.into(),
                    None => JObject::null(),
                };
                let text_obj = env.new_string(text).map_err(native)?;
                let res = java::static_method(
                    env,
                    CLASS,
                    "share",
                    "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
                    &[JValue::Object(&title_obj), JValue::Object(&text_obj)],
                );
                let error = java::clear_exception(env, res)
                    .and_then(|value| value.l())
                    .map_err(native)?;
                if error.is_null() {
                    Ok(ShareOutcome::Dispatched)
                } else {
                    let error = env
                        .as_cast::<JString>(&error)
                        .and_then(|s| s.try_to_string(env))
                        .map_err(native)?;
                    Err(InterAppError::Native(error))
                }
            })
        })
    }
}

fn native(error: jni::errors::Error) -> InterAppError {
    InterAppError::Native(error.to_string())
}
