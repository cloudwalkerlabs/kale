//! Android escape hatch for launching arbitrary Activities for a result via
//! `ComponentActivity.getActivityResultRegistry()`, and for returning results
//! when this app is itself launched for a result by another Android app.

use super::bindings::KaleActivityResult;
use super::callback::new_callback;
use super::inter_app;
use super::java::{self, JavaObject};
use super::ui::ACTIVITY;
use futures::channel::oneshot;
use jni::objects::{JObject, JString, JValue};
use jni::refs::IntoAuto;
use kale_core::{SetupContext, Signal};
use std::cell::RefCell;
use std::io;
use std::rc::Rc;

/// Standard Android `Activity.RESULT_OK` (`-1`).
pub const RESULT_OK: i32 = -1;
/// Standard Android `Activity.RESULT_CANCELED` (`0`).
pub const RESULT_CANCELED: i32 = 0;
/// Start of user-defined activity result codes (`Activity.RESULT_FIRST_USER`).
pub const RESULT_FIRST_USER: i32 = 1;

/// Typed Rust builder for constructing an `android.content.Intent`.
#[derive(Clone, Debug, Default)]
pub struct IntentSpec {
    action: Option<String>,
    data_uri: Option<String>,
    mime_type: Option<String>,
    package: Option<String>,
    component: Option<(String, String)>,
    categories: Vec<String>,
    flags: Option<i32>,
    string_extras: Vec<(String, String)>,
    int_extras: Vec<(String, i32)>,
    bool_extras: Vec<(String, bool)>,
}

impl IntentSpec {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn action(action: impl Into<String>) -> Self {
        Self {
            action: Some(action.into()),
            ..Self::default()
        }
    }

    pub fn data_uri(mut self, uri: impl Into<String>) -> Self {
        self.data_uri = Some(uri.into());
        self
    }

    pub fn mime_type(mut self, mime: impl Into<String>) -> Self {
        self.mime_type = Some(mime.into());
        self
    }

    pub fn package(mut self, package: impl Into<String>) -> Self {
        self.package = Some(package.into());
        self
    }

    pub fn component(mut self, package: impl Into<String>, class_name: impl Into<String>) -> Self {
        self.component = Some((package.into(), class_name.into()));
        self
    }

    pub fn category(mut self, category: impl Into<String>) -> Self {
        self.categories.push(category.into());
        self
    }

    pub fn flags(mut self, flags: i32) -> Self {
        self.flags = Some(flags);
        self
    }

    pub fn extra_string(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.string_extras.push((key.into(), value.into()));
        self
    }

    pub fn extra_int(mut self, key: impl Into<String>, value: i32) -> Self {
        self.int_extras.push((key.into(), value));
        self
    }

    pub fn extra_bool(mut self, key: impl Into<String>, value: bool) -> Self {
        self.bool_extras.push((key.into(), value));
        self
    }

    /// Materializes this specification into an `android.content.Intent` [`JavaObject`].
    pub fn build_intent(&self) -> io::Result<JavaObject> {
        let intent = JavaObject::construct("android/content/Intent", "()V", &[]);
        if let Some(action) = &self.action {
            java::with_env(|env| -> jni::errors::Result<()> {
                let value = env.new_string(action)?.auto();
                intent
                    .try_call(
                        env,
                        "setAction",
                        "(Ljava/lang/String;)Landroid/content/Intent;",
                        &[JValue::Object(&*value)],
                    )?
                    .l()?
                    .auto();
                Ok(())
            })
            .map_err(io::Error::other)?;
        }

        let parsed_uri = match &self.data_uri {
            Some(uri) => Some(
                java::with_env(|env| -> jni::errors::Result<JavaObject> {
                    let uri_str = env.new_string(uri)?.auto();
                    let res = java::static_method(
                        env,
                        "android/net/Uri",
                        "parse",
                        "(Ljava/lang/String;)Landroid/net/Uri;",
                        &[JValue::Object(&*uri_str)],
                    );
                    let parsed = java::clear_exception(env, res)?.l()?.auto();
                    Ok(JavaObject::new(env, &*parsed))
                })
                .map_err(io::Error::other)?,
            ),
            None => None,
        };

        match (&parsed_uri, &self.mime_type) {
            (Some(uri), Some(mime)) => {
                java::with_env(|env| -> jni::errors::Result<()> {
                    let mime = env.new_string(mime)?.auto();
                    intent
                        .try_call(
                            env,
                            "setDataAndType",
                            "(Landroid/net/Uri;Ljava/lang/String;)Landroid/content/Intent;",
                            &[JValue::Object(uri.as_obj()), JValue::Object(&*mime)],
                        )?
                        .l()?
                        .auto();
                    Ok(())
                })
                .map_err(io::Error::other)?;
            }
            (Some(uri), None) => {
                java::with_env(|env| -> jni::errors::Result<()> {
                    intent
                        .try_call(
                            env,
                            "setData",
                            "(Landroid/net/Uri;)Landroid/content/Intent;",
                            &[JValue::Object(uri.as_obj())],
                        )?
                        .l()?
                        .auto();
                    Ok(())
                })
                .map_err(io::Error::other)?;
            }
            (None, Some(mime)) => {
                java::with_env(|env| -> jni::errors::Result<()> {
                    let mime = env.new_string(mime)?.auto();
                    intent
                        .try_call(
                            env,
                            "setType",
                            "(Ljava/lang/String;)Landroid/content/Intent;",
                            &[JValue::Object(&*mime)],
                        )?
                        .l()?
                        .auto();
                    Ok(())
                })
                .map_err(io::Error::other)?;
            }
            (None, None) => {}
        }

        if let Some(pkg) = &self.package {
            java::with_env(|env| -> jni::errors::Result<()> {
                let pkg = env.new_string(pkg)?.auto();
                intent
                    .try_call(
                        env,
                        "setPackage",
                        "(Ljava/lang/String;)Landroid/content/Intent;",
                        &[JValue::Object(&*pkg)],
                    )?
                    .l()?
                    .auto();
                Ok(())
            })
            .map_err(io::Error::other)?;
        }

        if let Some((pkg, cls)) = &self.component {
            java::with_env(|env| -> jni::errors::Result<()> {
                let pkg = env.new_string(pkg)?.auto();
                let cls = env.new_string(cls)?.auto();
                intent
                    .try_call(
                        env,
                        "setClassName",
                        "(Ljava/lang/String;Ljava/lang/String;)Landroid/content/Intent;",
                        &[JValue::Object(&*pkg), JValue::Object(&*cls)],
                    )?
                    .l()?
                    .auto();
                Ok(())
            })
            .map_err(io::Error::other)?;
        }

        for category in &self.categories {
            java::with_env(|env| -> jni::errors::Result<()> {
                let category = env.new_string(category)?.auto();
                intent
                    .try_call(
                        env,
                        "addCategory",
                        "(Ljava/lang/String;)Landroid/content/Intent;",
                        &[JValue::Object(&*category)],
                    )?
                    .l()?
                    .auto();
                Ok(())
            })
            .map_err(io::Error::other)?;
        }

        if let Some(flags) = self.flags {
            java::with_env(|env| -> jni::errors::Result<()> {
                intent
                    .try_call(
                        env,
                        "setFlags",
                        "(I)Landroid/content/Intent;",
                        &[JValue::Int(flags)],
                    )?
                    .l()?
                    .auto();
                Ok(())
            })
            .map_err(io::Error::other)?;
        }

        for (key, value) in &self.string_extras {
            java::with_env(|env| -> jni::errors::Result<()> {
                let key = env.new_string(key)?.auto();
                let value = env.new_string(value)?.auto();
                intent
                    .try_call(
                        env,
                        "putExtra",
                        "(Ljava/lang/String;Ljava/lang/String;)Landroid/content/Intent;",
                        &[JValue::Object(&*key), JValue::Object(&*value)],
                    )?
                    .l()?
                    .auto();
                Ok(())
            })
            .map_err(io::Error::other)?;
        }

        for (key, value) in &self.int_extras {
            java::with_env(|env| -> jni::errors::Result<()> {
                let key = env.new_string(key)?.auto();
                intent
                    .try_call(
                        env,
                        "putExtra",
                        "(Ljava/lang/String;I)Landroid/content/Intent;",
                        &[JValue::Object(&*key), JValue::Int(*value)],
                    )?
                    .l()?
                    .auto();
                Ok(())
            })
            .map_err(io::Error::other)?;
        }

        for (key, value) in &self.bool_extras {
            java::with_env(|env| -> jni::errors::Result<()> {
                let key = env.new_string(key)?.auto();
                intent
                    .try_call(
                        env,
                        "putExtra",
                        "(Ljava/lang/String;Z)Landroid/content/Intent;",
                        &[JValue::Object(&*key), JValue::Bool(*value)],
                    )?
                    .l()?
                    .auto();
                Ok(())
            })
            .map_err(io::Error::other)?;
        }

        Ok(intent)
    }
}

/// Conversion into a JNI `android.content.Intent` [`JavaObject`].
pub trait IntoAndroidIntent {
    fn into_android_intent(self) -> io::Result<JavaObject>;
}

impl IntoAndroidIntent for IntentSpec {
    fn into_android_intent(self) -> io::Result<JavaObject> {
        self.build_intent()
    }
}

impl IntoAndroidIntent for &IntentSpec {
    fn into_android_intent(self) -> io::Result<JavaObject> {
        self.build_intent()
    }
}

impl IntoAndroidIntent for JavaObject {
    fn into_android_intent(self) -> io::Result<JavaObject> {
        let is_intent = java::with_env(|env| {
            let result = env.is_instance_of(self.as_obj(), jni::jni_str!("android/content/Intent"));
            java::clear_exception(env, result)
        })
        .map_err(io::Error::other)?;
        if !is_intent {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Expected an android.content.Intent",
            ));
        }
        Ok(self)
    }
}

/// Result returned by an external Android `Activity`.
#[derive(Clone)]
pub struct ActivityResult {
    pub result_code: i32,
    pub data: Option<JavaObject>,
}

impl ActivityResult {
    pub fn is_ok(&self) -> bool {
        self.result_code == RESULT_OK
    }

    pub fn is_canceled(&self) -> bool {
        self.result_code == RESULT_CANCELED
    }

    /// Reads `data.getDataString()` when a data `Intent` with a URI was returned.
    pub fn data_uri(&self) -> Option<String> {
        self.data
            .as_ref()?
            .try_call_string("getDataString")
            .ok()
            .flatten()
    }

    /// Reads a string extra from the returned `Intent`.
    pub fn string_extra(&self, key: &str) -> Option<String> {
        let data = self.data.as_ref()?;
        java::with_env(|env| -> jni::errors::Result<Option<String>> {
            let key = env.new_string(key)?.auto();
            let value = data
                .try_call(
                    env,
                    "getStringExtra",
                    "(Ljava/lang/String;)Ljava/lang/String;",
                    &[JValue::Object(&*key)],
                )?
                .l()?;
            if value.is_null() {
                return Ok(None);
            }
            let value = value.auto();
            let string = env.as_cast::<JString>(&*value)?;
            Ok(Some(string.try_to_string(env)?))
        })
        .ok()
        .flatten()
    }

    /// Reads an integer extra from the returned `Intent`, falling back to `default`.
    pub fn int_extra(&self, key: &str, default: i32) -> i32 {
        let Some(data) = self.data.as_ref() else {
            return default;
        };
        java::with_env(|env| -> jni::errors::Result<i32> {
            let key = env.new_string(key)?.auto();
            data.try_call(
                env,
                "getIntExtra",
                "(Ljava/lang/String;I)I",
                &[JValue::Object(&*key), JValue::Int(default)],
            )?
            .i()
        })
        .unwrap_or(default)
    }

    /// Reads a boolean extra from the returned `Intent`, falling back to `default`.
    pub fn bool_extra(&self, key: &str, default: bool) -> bool {
        let Some(data) = self.data.as_ref() else {
            return default;
        };
        java::with_env(|env| -> jni::errors::Result<bool> {
            let key = env.new_string(key)?.auto();
            data.try_call(
                env,
                "getBooleanExtra",
                "(Ljava/lang/String;Z)Z",
                &[JValue::Object(&*key), JValue::Bool(default)],
            )?
            .z()
        })
        .unwrap_or(default)
    }
}

type Completion = Box<dyn FnOnce(io::Result<ActivityResult>)>;
type Dismiss = Box<dyn FnOnce()>;

struct Request {
    complete: RefCell<Option<Completion>>,
    dismiss: RefCell<Option<Dismiss>>,
}

struct LauncherState {
    activity: Option<JavaObject>,
    alive: RefCell<bool>,
    pending: RefCell<Option<Rc<Request>>>,
}

/// Component-scoped launcher for calling arbitrary Android Activities for a result.
#[derive(Clone)]
pub struct ActivityResultLauncher {
    state: Rc<LauncherState>,
}

/// Creates a launcher scoped to `ctx`. Disposing `ctx` abandons any in-flight
/// request and ignores late results.
pub fn use_activity_result(ctx: &SetupContext) -> ActivityResultLauncher {
    let activity = ctx.use_context(&ACTIVITY).map(|activity| activity.read());
    let state = Rc::new(LauncherState {
        activity,
        alive: RefCell::new(true),
        pending: RefCell::new(None),
    });
    ctx.on_cleanup({
        let state = state.clone();
        move || {
            *state.alive.borrow_mut() = false;
            if let Some(request) = state.pending.take() {
                request.complete.take();
                if let Some(dismiss) = request.dismiss.take() {
                    dismiss();
                }
            }
        }
    });
    ActivityResultLauncher { state }
}

impl ActivityResultLauncher {
    /// Launches `intent` via `ActivityResultRegistry` and delivers the result
    /// on the UI thread at most once. At most one request may be in flight per
    /// launcher handle (and its clones).
    pub fn start_for_result(
        &self,
        intent: impl IntoAndroidIntent,
        complete: impl FnOnce(io::Result<ActivityResult>) + 'static,
    ) -> io::Result<()> {
        if !*self.state.alive.borrow() {
            return Err(io::Error::other(
                "The activity result launcher's component was disposed",
            ));
        }
        if self.state.pending.borrow().is_some() {
            return Err(io::Error::new(
                io::ErrorKind::WouldBlock,
                "An activity result request is already pending",
            ));
        }
        let binding =
            java::with_env(java::try_app_binding::<KaleActivityResult>).ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::Unsupported,
                    "ActivityResultLauncher requires an updated Kale Android library",
                )
            })?;
        let activity = self
            .state
            .activity
            .clone()
            .or_else(inter_app::active_activity)
            .ok_or_else(|| io::Error::other("No active Android Activity is attached"))?;
        let intent = intent.into_android_intent()?;
        if activity.call_bool("isDestroyed") || activity.call_bool("isFinishing") {
            return Err(io::Error::other("The host activity is no longer available"));
        }

        let request = Rc::new(Request {
            complete: RefCell::new(Some(Box::new(complete))),
            dismiss: RefCell::new(None),
        });
        self.state.pending.replace(Some(request.clone()));

        let native_request = java::with_env_checked("KaleActivityResult.<init>", |env| {
            let obj = binding.new(env)?.auto();
            Ok(JavaObject::new(env, &obj))
        });
        let weak_state = Rc::downgrade(&self.state);
        let weak_request = Rc::downgrade(&request);
        let callback = new_callback({
            let native_request = native_request.clone();
            move || {
                if let (Some(state), Some(request)) = (weak_state.upgrade(), weak_request.upgrade())
                    && let Some(complete) = request.complete.take()
                {
                    state.pending.take();
                    request.dismiss.take();
                    complete(read_result(&native_request));
                }
            }
        });

        let error = java::with_env_checked("KaleActivityResult.launch", |env| {
            let receiver = binding.bind(env, native_request.as_obj())?;
            let error =
                receiver.launch(env, activity.as_obj(), intent.as_obj(), callback.as_obj())?;
            error
                .map(|error| error.auto().try_to_string(env))
                .transpose()
        });

        if let Some(error) = error {
            if request.complete.take().is_some() {
                self.state.pending.take();
            }
            return Err(io::Error::other(error));
        }

        let dismiss: Dismiss = Box::new(move || {
            java::with_env_checked("KaleActivityResult.abandon", |env| {
                let binding = java::app_binding::<KaleActivityResult>(env)?;
                binding.bind(env, native_request.as_obj())?.abandon(env)
            });
        });
        if !*self.state.alive.borrow() {
            dismiss();
            return Ok(());
        }
        request.dismiss.replace(Some(dismiss));
        Ok(())
    }

    /// Async wrapper over [`Self::start_for_result`]. Dropping the returned
    /// future does not cancel the external activity, but discards its result.
    pub async fn launch(&self, intent: impl IntoAndroidIntent) -> io::Result<ActivityResult> {
        let (sender, receiver) = oneshot::channel();
        self.start_for_result(intent, move |result| {
            let _ = sender.send(result);
        })?;
        receiver
            .await
            .map_err(|_| io::Error::other("Activity result request was abandoned"))?
    }
}

fn read_result(request: &JavaObject) -> io::Result<ActivityResult> {
    java::with_env(|env| -> jni::errors::Result<io::Result<ActivityResult>> {
        let binding = java::app_binding::<KaleActivityResult>(env)?;
        let receiver = binding.bind(env, request.as_obj())?;
        if let Some(error) = receiver.error(env)? {
            let error = error.auto();
            let message = error.try_to_string(env)?;
            return Ok(Err(io::Error::other(message)));
        }
        let result_code = receiver.resultCode(env)?;
        let data = receiver
            .data(env)?
            .and_then(|obj| JavaObject::from_local(env, obj));
        Ok(Ok(ActivityResult { result_code, data }))
    })
    .map_err(io::Error::other)?
}

/// Returns the `Intent` that started the current Android `Activity`, if any.
/// Later deep links are delivered through `ExternalApps::on_activation`.
pub fn launch_intent(ctx: &SetupContext) -> Option<JavaObject> {
    let activity = ctx
        .use_context(&ACTIVITY)
        .map(|a| a.read())
        .or_else(inter_app::active_activity)?;
    activity.call_object("getIntent", "()Landroid/content/Intent;", &[])
}

/// Sets the result of the host Android `Activity` and finishes it, for apps
/// launched via another app's `startActivityForResult`.
pub fn finish_with_result(
    ctx: &SetupContext,
    result_code: i32,
    data: Option<impl IntoAndroidIntent>,
) -> io::Result<()> {
    let activity = ctx
        .use_context(&ACTIVITY)
        .map(|a| a.read())
        .or_else(inter_app::active_activity)
        .ok_or_else(|| io::Error::other("No active Android Activity is attached"))?;
    let intent = data
        .map(IntoAndroidIntent::into_android_intent)
        .transpose()?;
    java::with_env(|env| -> io::Result<()> {
        let binding = inter_app::try_binding(env).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::Unsupported,
                "finish_with_result requires an updated Kale Android library",
            )
        })?;
        let null_intent = JObject::null();
        let intent_obj = match &intent {
            Some(obj) => obj.as_obj(),
            None => &null_intent,
        };
        let res = binding.finishWithResult(env, activity.as_obj(), result_code, intent_obj);
        java::clear_exception(env, res).map_err(io::Error::other)
    })
}
