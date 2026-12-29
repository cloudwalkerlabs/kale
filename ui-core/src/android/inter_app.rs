use super::bindings::KaleInterApp;
use super::java;
use crate::inter_app::*;
use jni::objects::{JClass, JString};
use jni::refs::IntoAuto;
use jni::{Env, EnvUnowned};
use kale_core::SetupContext;
use std::cell::{OnceCell, RefCell};
use std::ffi::c_void;
use std::sync::Arc;

const NATIVES: &[(&str, &str, *mut c_void)] = &[(
    "nativeOpenUrl",
    "(Ljava/lang/String;)V",
    open_url as *mut c_void,
)];

pub(crate) fn try_binding(env: &mut Env) -> Option<Arc<KaleInterApp>> {
    java::try_app_binding_with_natives::<KaleInterApp>(env, NATIVES)
}

thread_local! {
    // Launch intents can arrive before nativeCreate builds the app root.
    static EVENTS: RefCell<Option<ActivationEvents>> = const { RefCell::new(None) };
    static SENDER: OnceCell<ActivationSender> = const { OnceCell::new() };
}

pub(crate) fn register(env: &mut Env) {
    // Older Android support libraries can still run apps without KaleInterApp.
    let _ = try_binding(env);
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
    java::with_env(|env| {
        let binding = try_binding(env)?;
        let activity = java::checked(env, "KaleInterApp.activeActivity", |env| {
            binding.activeActivity(env)
        })?;
        super::JavaObject::from_local(env, activity)
    })
}

struct Android;

impl Backend for Android {
    fn open_url(&self, url: String) -> Task<bool> {
        Box::pin(async move {
            java::with_env(|env| {
                let Some(binding) = try_binding(env) else {
                    return Err(InterAppError::Unavailable);
                };
                let url = env.new_string(url).map_err(native)?.auto();
                let res = binding.openUrl(env, &url);
                let code = java::clear_exception(env, res).map_err(native)?;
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
            let text = content.combined_text();
            let title = content.title;
            java::with_env(|env| {
                let Some(binding) = try_binding(env) else {
                    return Err(InterAppError::Unavailable);
                };
                let title_obj = title
                    .map(|title| env.new_string(title).map(IntoAuto::auto))
                    .transpose()
                    .map_err(native)?;
                let null_title = JString::null();
                let title_ref = title_obj.as_deref().unwrap_or(&null_title);
                let text_obj = env.new_string(text).map_err(native)?.auto();
                let res = binding.share(env, title_ref, &text_obj);
                let error = java::clear_exception(env, res).map_err(native)?;
                match error {
                    None => Ok(ShareOutcome::Dispatched),
                    Some(error) => {
                        let error = error.auto();
                        Err(InterAppError::Native(
                            error.try_to_string(env).map_err(native)?,
                        ))
                    }
                }
            })
        })
    }
}

fn native(error: jni::errors::Error) -> InterAppError {
    InterAppError::Native(error.to_string())
}
