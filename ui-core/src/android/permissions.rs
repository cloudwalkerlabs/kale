use super::{
    ACTIVITY, JavaObject,
    bindings::KalePermissions,
    callback::{new_callback, release_callback},
    java,
    platform::Android,
};
use crate::widgets::permission::*;
use jni::objects::JValue;
use jni::refs::IntoAuto;
use kale_core::{ContextKey, SetupContext, Signal};
use std::cell::RefCell;

static SLOT: ContextKey<Slot> = ContextKey::new();

pub(crate) fn provide_host(ctx: &SetupContext) {
    ctx.set_static_context(&SLOT, Slot::default());
}

fn name(permission: Permission) -> &'static str {
    match permission {
        Permission::Camera => "android.permission.CAMERA",
        Permission::Microphone => "android.permission.RECORD_AUDIO",
    }
}

/// Android's hint for explaining a request. A false result does not imply
/// permanent denial. Ask through the component's handle before showing an
/// explanation.
pub fn should_show_permission_rationale(
    handle: &PermissionHandle,
) -> Result<bool, PermissionError> {
    handle.should_show_rationale()
}

fn activity_rationale(activity: &JavaObject, name: &str) -> Result<bool, PermissionError> {
    java::with_env(|env| {
        let destroyed = activity
            .try_call(env, "isDestroyed", "()Z", &[])
            .and_then(|v| v.z())
            .map_err(native)?;
        let finishing = activity
            .try_call(env, "isFinishing", "()Z", &[])
            .and_then(|v| v.z())
            .map_err(native)?;
        if destroyed || finishing {
            return Err(PermissionError::HostUnavailable);
        }
        let name = env.new_string(name).map_err(native)?.auto();
        activity
            .try_call(
                env,
                "shouldShowRequestPermissionRationale",
                "(Ljava/lang/String;)Z",
                &[JValue::Object(&name)],
            )
            .and_then(|v| v.z())
            .map_err(native)
    })
}

impl PermissionPlatform for Android {
    fn permission(ctx: &SetupContext, permission: Permission) -> PermissionHandle {
        let activity = ctx.use_context(&ACTIVITY).map(|activity| activity.read());
        let slot = ctx
            .use_context(&SLOT)
            .map(|slot| slot.read())
            .unwrap_or_default();
        let name = name(permission);
        PermissionHandle::new(
            ctx,
            Backend {
                slot,
                check: Box::new({
                    let activity = activity.clone();
                    move || {
                        let activity = activity.as_ref().ok_or(PermissionError::HostUnavailable)?;
                        match call(activity, name, None)? {
                            0 => Ok(Access::Promptable),
                            1 => Ok(Access::Decided(PermissionStatus::Granted)),
                            _ => Err(PermissionError::Unsupported),
                        }
                    }
                }),
                launch: Box::new({
                    let activity = activity.clone();
                    move |finish| {
                        let activity = activity.as_ref().ok_or(PermissionError::HostUnavailable)?;
                        let finish = RefCell::new(Some(finish));
                        let callback = new_callback(move || {
                            if let Some(finish) = finish.take() {
                                finish();
                            }
                        });
                        // The host takes ownership only on successful launch.
                        match call(activity, name, Some(&callback)) {
                            Ok(_) => Ok(()),
                            Err(error) => {
                                release_callback(&callback);
                                Err(error)
                            }
                        }
                    }
                }),
                rationale: Box::new(move || {
                    let activity = activity.as_ref().ok_or(PermissionError::HostUnavailable)?;
                    activity_rationale(activity, name)
                }),
            },
        )
    }
}

fn call(
    activity: &JavaObject,
    name: &str,
    callback: Option<&JavaObject>,
) -> Result<i32, PermissionError> {
    java::with_env(|env| {
        let Some(binding) = java::try_app_binding::<KalePermissions>(env) else {
            return Err(PermissionError::Unsupported);
        };
        let name = env.new_string(name).map_err(native)?.auto();
        let result = match callback {
            None => binding.check(env, activity.as_obj(), &name),
            Some(callback) => binding.launch(env, activity.as_obj(), &name, callback.as_obj()),
        };
        match java::clear_exception(env, result).map_err(native)? {
            -1 => Err(PermissionError::HostUnavailable),
            -2 => Err(PermissionError::MissingDeclaration),
            -3 => Err(PermissionError::Busy),
            code => Ok(code),
        }
    })
}

fn native(error: jni::errors::Error) -> PermissionError {
    PermissionError::Native(error.to_string())
}
