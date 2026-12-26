use super::{app, java};
use crate::notifications::*;
use futures::channel::oneshot;
use jni::objects::{JClass, JString, JValue};
use jni::strings::JNIString;
use jni::{Env, EnvUnowned};
use kale_core::SetupContext;
use std::cell::{OnceCell, RefCell};
use std::ffi::c_void;

const CLASS: &str = "io/cloudwalkerlabs/kale/KaleNotifications";

thread_local! {
    // Launch intents can arrive before nativeCreate builds the app root.
    static EVENTS: RefCell<Option<OpenEvents>> = const { RefCell::new(None) };
    static SENDER: OnceCell<OpenSender> = const { OnceCell::new() };
    static PROMPT: RefCell<Option<oneshot::Sender<()>>> = const { RefCell::new(None) };
}

pub fn register(env: &mut Env) {
    // Older Android support libraries can still run apps without notifications.
    if env.find_class(JNIString::new(CLASS)).is_err() {
        let _ = env.exception_clear();
        return;
    }
    app::register(
        env,
        CLASS,
        &[
            ("nativeOpen", "(Ljava/lang/String;)V", open as *mut c_void),
            (
                "nativePermissionResult",
                "()V",
                permission_result as *mut c_void,
            ),
        ],
    );
}

extern "system" fn open(_: EnvUnowned, _: JClass, id: JString) {
    java::with_env(|env| {
        if let Ok(id) = id.try_to_string(env) {
            sender().open(&id);
        }
    });
}

extern "system" fn permission_result(_: EnvUnowned, _: JClass) {
    if let Some(sender) = PROMPT.with(|slot| slot.take()) {
        let _ = sender.send(());
    }
}

fn sender() -> OpenSender {
    SENDER.with(|slot| {
        slot.get_or_init(|| {
            let events = OpenEvents::new();
            let sender = events.sender.clone();
            EVENTS.with(|slot| slot.replace(Some(events)));
            sender
        })
        .clone()
    })
}

pub fn install(ctx: &SetupContext) {
    sender();
    let events = EVENTS.with(|slot| slot.take().unwrap());
    Notifications::install(ctx, Android, events);
}

struct Android;

fn status() -> Result<NotificationPermission, NotificationError> {
    if java::app_class(CLASS).is_none() {
        return Err(NotificationError::Unavailable);
    }
    java::with_env(
        |env| match call(env, "permission", "()I", &[]).and_then(|value| value.i()) {
            Ok(0) => Ok(NotificationPermission::NotDetermined),
            Ok(1) => Ok(NotificationPermission::Granted),
            Ok(2) => Ok(NotificationPermission::Denied),
            _ => Err(NotificationError::Unavailable),
        },
    )
}

impl Backend for Android {
    fn permission(&self, request: bool) -> Task<NotificationPermission> {
        Box::pin(async move {
            let current = status()?;
            if !request || current == NotificationPermission::Granted {
                return Ok(current);
            }
            if PROMPT.with(|slot| slot.borrow().is_some()) {
                return Err(NotificationError::Native(
                    "A permission request is already pending".into(),
                ));
            }
            struct PromptGuard;
            impl Drop for PromptGuard {
                fn drop(&mut self) {
                    PROMPT.with(|slot| slot.take());
                }
            }
            let (sender, receiver) = oneshot::channel();
            PROMPT.with(|slot| slot.replace(Some(sender)));
            let _guard = PromptGuard;
            let launched = java::with_env(|env| {
                let result = java::static_method(env, CLASS, "request", "()Z", &[]);
                java::clear_exception(env, result)
                    .and_then(|value| value.z())
                    .map_err(native)
            });
            if !matches!(launched, Ok(true)) {
                return launched.map(|_| current);
            }
            receiver.await.map_err(|_| NotificationError::Unavailable)?;
            status()
        })
    }

    fn post(&self, id: NotificationId, content: NotificationContent) -> Task<()> {
        Box::pin(async move {
            if status()? != NotificationPermission::Granted {
                return Err(NotificationError::Denied);
            }
            java::with_env(|env| {
                let id = env.new_string(id.to_string()).map_err(native)?;
                let title = env.new_string(content.title).map_err(native)?;
                let body = env.new_string(content.body).map_err(native)?;
                call(
                    env,
                    "post",
                    "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)V",
                    &[
                        JValue::Object(&id),
                        JValue::Object(&title),
                        JValue::Object(&body),
                    ],
                )
                .map_err(native)?;
                Ok(())
            })
        })
    }

    fn withdraw(&self, id: NotificationId) -> Task<()> {
        Box::pin(async move {
            status()?;
            java::with_env(|env| {
                let id = env.new_string(id.to_string()).map_err(native)?;
                call(
                    env,
                    "withdraw",
                    "(Ljava/lang/String;)V",
                    &[JValue::Object(&id)],
                )
                .map_err(native)?;
                Ok(())
            })
        })
    }
}

fn call<'local>(
    env: &mut Env<'local>,
    name: &str,
    signature: &str,
    args: &[JValue],
) -> jni::errors::Result<jni::JValueOwned<'local>> {
    let result = java::static_method(env, CLASS, name, signature, args);
    java::clear_exception(env, result)
}

fn native(error: jni::errors::Error) -> NotificationError {
    NotificationError::Native(error.to_string())
}
