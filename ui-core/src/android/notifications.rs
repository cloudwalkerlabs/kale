use super::bindings::KaleNotifications;
use super::java;
use crate::notifications::*;
use futures::channel::oneshot;
use jni::objects::{JClass, JString};
use jni::refs::IntoAuto;
use jni::{Env, EnvUnowned};
use kale_core::SetupContext;
use std::cell::{OnceCell, RefCell};
use std::ffi::c_void;
use std::sync::Arc;

const NATIVES: &[(&str, &str, *mut c_void)] = &[
    ("nativeOpen", "(Ljava/lang/String;)V", open as *mut c_void),
    (
        "nativePermissionResult",
        "()V",
        permission_result as *mut c_void,
    ),
];

fn try_binding(env: &mut Env) -> Option<Arc<KaleNotifications>> {
    java::try_app_binding_with_natives::<KaleNotifications>(env, NATIVES)
}

thread_local! {
    // Launch intents can arrive before nativeCreate builds the app root.
    static EVENTS: RefCell<Option<OpenEvents>> = const { RefCell::new(None) };
    static SENDER: OnceCell<OpenSender> = const { OnceCell::new() };
    static PROMPT: RefCell<Option<oneshot::Sender<()>>> = const { RefCell::new(None) };
}

pub fn register(env: &mut Env) {
    // Older Android support libraries can still run apps without notifications.
    let _ = try_binding(env);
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
    java::with_env(|env| {
        let Some(binding) = try_binding(env) else {
            return Err(NotificationError::Unavailable);
        };
        let result = binding.permission(env);
        match java::clear_exception(env, result) {
            Ok(0) => Ok(NotificationPermission::NotDetermined),
            Ok(1) => Ok(NotificationPermission::Granted),
            Ok(2) => Ok(NotificationPermission::Denied),
            _ => Err(NotificationError::Unavailable),
        }
    })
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
                let binding = try_binding(env).ok_or(NotificationError::Unavailable)?;
                let result = binding.request(env);
                java::clear_exception(env, result).map_err(native)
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
                let binding = try_binding(env).ok_or(NotificationError::Unavailable)?;
                let id = env.new_string(id.to_string()).map_err(native)?.auto();
                let title = env.new_string(content.title).map_err(native)?.auto();
                let body = env.new_string(content.body).map_err(native)?.auto();
                let result = binding.post(env, &id, &title, &body);
                java::clear_exception(env, result).map_err(native)?;
                Ok(())
            })
        })
    }

    fn withdraw(&self, id: NotificationId) -> Task<()> {
        Box::pin(async move {
            status()?;
            java::with_env(|env| {
                let binding = try_binding(env).ok_or(NotificationError::Unavailable)?;
                let id = env.new_string(id.to_string()).map_err(native)?.auto();
                let result = binding.withdraw(env, &id);
                java::clear_exception(env, result).map_err(native)?;
                Ok(())
            })
        })
    }
}

fn native(error: jni::errors::Error) -> NotificationError {
    NotificationError::Native(error.to_string())
}
