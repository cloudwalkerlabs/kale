use crate::android::callback::new_callback;
use crate::android::{JavaObject, java};
use crate::widgets::{
    Alert, AlertActionRole, AlertPlatform, ContextMenu, ContextMenuPlatform, HostedView,
    NativeView, Sheet, SheetPlatform, ToastHost, ToastPlatform, bind_sheet, row_content,
};
use jni::Env;
use jni::objects::{JObject, JValue};
use kale_core::{SetupContext, Signal};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

const CLASS: &str = "io/cloudwalkerlabs/kale/KaleDialogs";

pub(crate) fn register_class(env: &mut Env) {
    crate::android::app::register(env, CLASS, &[]);
}

fn new_string_array<'a>(env: &mut Env<'a>, items: &[String]) -> jni::objects::JObjectArray<'a> {
    let string_class = env.find_class(jni::jni_str!("java/lang/String"));
    let string_class = java::check(env, string_class, "String");
    let array = env.new_object_array(items.len() as i32, &string_class, JObject::null());
    let array = java::check(env, array, "String[]");
    for (index, text) in items.iter().enumerate() {
        let jstr = env.new_string(text);
        let jstr = java::check(env, jstr, "alert/menu label");
        let res = array.set_element(env, index, &jstr);
        java::check(env, res, "set String[]");
        env.delete_local_ref(jstr);
    }
    env.delete_local_ref(string_class);
    array
}

fn new_callback_array<'a>(
    env: &mut Env<'a>,
    callbacks: &[JavaObject],
) -> jni::objects::JObjectArray<'a> {
    let cb_class =
        java::app_class(crate::android::callback::CLASS).expect("NativeCallback class registered");
    let array = env.new_object_array(callbacks.len() as i32, &**cb_class, JObject::null());
    let array = java::check(env, array, "NativeCallback[]");
    for (index, cb) in callbacks.iter().enumerate() {
        let res = array.set_element(env, index, cb.as_obj());
        java::check(env, res, "set NativeCallback[]");
    }
    array
}

struct AndroidAlertHandle {
    dialog: JavaObject,
    callbacks: Vec<JavaObject>,
    on_dismiss: JavaObject,
}

impl AndroidAlertHandle {
    fn release_callbacks_and_dismiss(&self) {
        self.release_callbacks();
        self.dialog.call_void("dismiss", "()V", &[]);
    }

    fn release_callbacks(&self) {
        for cb in &self.callbacks {
            cb.call_void("release", "()V", &[]);
        }
        self.on_dismiss.call_void("release", "()V", &[]);
    }
}

impl AlertPlatform for super::platform::Android {
    fn mount_alert(ctx: &mut SetupContext, alert: Alert<Self>) {
        let activity = super::activity(ctx);
        let open = alert.open.clone();
        let actions = Rc::new(alert.resolved_actions());
        let title = alert.title;
        let message = alert.message;
        let scheme = ctx.use_context(&super::window::COLOR_SCHEME_OVERRIDE);
        let active: Rc<RefCell<Option<AndroidAlertHandle>>> = Rc::new(RefCell::new(None));

        ctx.on_cleanup({
            let active = active.clone();
            move || {
                if let Some(handle) = active.borrow_mut().take() {
                    handle.release_callbacks_and_dismiss();
                }
            }
        });

        ctx.create_effect(move |_, previous| {
            let should_open = open.read();
            let mode = scheme.as_ref().and_then(Signal::read);
            // AlertDialog resolves its theme at construction. Release the old
            // dismissal callback before replacing it so the open signal stays true.
            if !should_open || previous != Some(mode) {
                if let Some(handle) = active.borrow_mut().take() {
                    handle.release_callbacks_and_dismiss();
                }
            }
            if should_open && active.borrow().is_none() {
                let labels: Vec<String> = actions.iter().map(|a| a.title.clone()).collect();
                let roles: Vec<i32> = actions
                    .iter()
                    .map(|a| match a.role {
                        AlertActionRole::Default => 0,
                        AlertActionRole::Cancel => 1,
                        AlertActionRole::Destructive => 2,
                    })
                    .collect();
                let callbacks: Vec<JavaObject> = actions
                    .iter()
                    .map(|a| {
                        let on_press = a.on_press.clone();
                        new_callback(move || on_press())
                    })
                    .collect();
                let open_cb = open.clone();
                let active_cb = active.clone();
                let on_dismiss = new_callback(move || {
                    if let Some(handle) = active_cb.borrow_mut().take() {
                        open_cb.update_if_changes(false);
                        handle.release_callbacks();
                    }
                });

                let dialog = {
                    java::with_env(|env| {
                    let j_title = env.new_string(title.read());
                    let j_title = java::check(env, j_title, "alert title");
                    let j_message = env.new_string(message.read());
                    let j_message = java::check(env, j_message, "alert message");
                    let j_labels = new_string_array(env, &labels);
                    let j_roles = env.new_int_array(roles.len());
                    let j_roles = java::check(env, j_roles, "alert roles");
                    java::check(
                        env,
                        j_roles.set_region(env, 0, &roles),
                        "set alert roles",
                    );
                    let j_callbacks = new_callback_array(env, &callbacks);
                    let dialog = java::call_static_object(
                        CLASS,
                        "showAlert",
                        "(Landroid/app/Activity;Ljava/lang/String;Ljava/lang/String;[Ljava/lang/String;[I[Lio/cloudwalkerlabs/kale/NativeCallback;Lio/cloudwalkerlabs/kale/NativeCallback;)Landroid/app/AlertDialog;",
                        &[
                            JValue::Object(activity.as_obj()),
                            JValue::Object(&j_title),
                            JValue::Object(&j_message),
                            JValue::Object(&j_labels),
                            JValue::Object(&j_roles),
                            JValue::Object(&j_callbacks),
                            JValue::Object(on_dismiss.as_obj()),
                        ],
                    )
                    .expect("showAlert returned null");
                    env.delete_local_ref(j_title);
                    env.delete_local_ref(j_message);
                    env.delete_local_ref(j_labels);
                    env.delete_local_ref(j_roles);
                    env.delete_local_ref(j_callbacks);
                    dialog
                    })
                };

                *active.borrow_mut() = Some(AndroidAlertHandle {
                    dialog,
                    callbacks,
                    on_dismiss,
                });
            }
            mode
        });
    }
}

struct AndroidSheetHandle {
    dialog: JavaObject,
    on_dismiss: JavaObject,
    dismissed: Rc<Cell<bool>>,
}

impl SheetPlatform for super::platform::Android {
    fn mount_sheet(ctx: &mut SetupContext, sheet: Sheet<Self>) {
        let activity = super::activity(ctx);
        let options = sheet.options();
        let peek_height_dp = options.peek_height.unwrap_or(-1.0);
        let start_expanded = options.should_start_expanded();
        let draggable = options.draggable;
        bind_sheet(
            ctx,
            sheet,
            move |view, on_native_dismiss| {
                let dismissed = Rc::new(Cell::new(false));
                let dismissed_cb = dismissed.clone();
                let on_dismiss = new_callback(move || {
                    if !dismissed_cb.replace(true) {
                        on_native_dismiss();
                    }
                });
                let dialog = java::call_static_object(
                    CLASS,
                    "showSheet",
                    "(Landroid/app/Activity;Landroid/view/View;FZZLio/cloudwalkerlabs/kale/NativeCallback;)Landroid/app/Dialog;",
                    &[
                        JValue::Object(activity.as_obj()),
                        JValue::Object(view.as_obj()),
                        JValue::Float(peek_height_dp),
                        JValue::Bool(start_expanded),
                        JValue::Bool(draggable),
                        JValue::Object(on_dismiss.as_obj()),
                    ],
                )
                .expect("showSheet returned null");
                AndroidSheetHandle {
                    dialog,
                    on_dismiss,
                    dismissed,
                }
            },
            |handle| {
                handle.dismissed.set(true);
                handle.dialog.call_void("dismiss", "()V", &[]);
                handle.on_dismiss.call_void("release", "()V", &[]);
            },
        );
    }
}

impl ContextMenuPlatform for super::platform::Android {
    fn mount_context_menu(ctx: &mut SetupContext, menu: ContextMenu<Self>) {
        let modifier = menu.view_modifier();
        let items = menu.items;
        let child = menu.child;
        NativeView::from_parts(
            move |ctx| {
                let host = HostedView::new(
                    &ctx.scope(),
                    ctx.component_id(),
                    &super::VIEW_REGISTRY_KEY,
                    |ctx| {
                        ctx.boxed_child(row_content::<super::flex::Flex>(child));
                    },
                );
                let view = host
                    .view()
                    .expect("context menu Flex must register a root view");
                let labels: Vec<String> = items.iter().map(|i| i.title.clone()).collect();
                let callbacks: Vec<JavaObject> = items
                    .into_iter()
                    .map(|item| {
                        let on_press = item.on_press;
                        new_callback(move || on_press())
                    })
                    .collect();
                {
                    java::with_env(|env| {
                    let j_labels = new_string_array(env, &labels);
                    let j_callbacks = new_callback_array(env, &callbacks);
                    java::call_static_void(
                        CLASS,
                        "attachContextMenu",
                        "(Landroid/view/View;[Ljava/lang/String;[Lio/cloudwalkerlabs/kale/NativeCallback;)V",
                        &[
                            JValue::Object(view.as_obj()),
                            JValue::Object(&j_labels),
                            JValue::Object(&j_callbacks),
                        ],
                    );
                    env.delete_local_ref(j_labels);
                    env.delete_local_ref(j_callbacks);
                    })
                }
                ctx.on_cleanup(move || {
                    for cb in callbacks {
                        cb.call_void("release", "()V", &[]);
                    }
                    drop(host);
                });
                view
            },
            |view| view,
            |_, _| {},
            modifier,
            &super::VIEW_REGISTRY_KEY,
        )
        .setup_in_component(ctx);
    }
}

impl ToastPlatform for super::platform::Android {
    fn mount_toast_host(ctx: &mut SetupContext, host: ToastHost<Self>) {
        let activity = super::activity(ctx);
        let controller = host.controller().clone();
        let current = controller.current();
        let active: Rc<RefCell<Option<JavaObject>>> = Rc::new(RefCell::new(None));

        ctx.on_cleanup({
            let active = active.clone();
            move || {
                if let Some(handle) = active.borrow_mut().take() {
                    handle.call_void("dismiss", "()V", &[]);
                }
            }
        });

        ctx.create_effect(move |_, _| {
            if let Some(prev) = active.borrow_mut().take() {
                prev.call_void("dismiss", "()V", &[]);
            }
            let Some(item) = current.read() else {
                return;
            };
            let toast_id = item.id;
            let duration_ms = item.toast.duration.as_duration().as_millis().min(i64::MAX as u128) as i64;
            let on_action = item.toast.action.as_ref().map(|_| {
                let controller_cb = controller.clone();
                new_callback(move || {
                    controller_cb.trigger_action(toast_id);
                })
            });
            let on_dismiss = {
                let controller_cb = controller.clone();
                new_callback(move || {
                    controller_cb.complete(toast_id);
                })
            };

            let handle = java::with_env(|env| {
                let j_msg = env.new_string(&item.toast.message);
                let j_msg = java::check(env, j_msg, "toast message");
                let j_action = item.toast.action.as_ref().map(|a| {
                    let s = env.new_string(&a.label);
                    java::check(env, s, "toast action label")
                });
                let null = JObject::null();
                let action_obj: &JObject = match &j_action {
                    Some(s) => s,
                    None => &null,
                };
                let on_action_obj: &JObject = match &on_action {
                    Some(cb) => cb.as_obj(),
                    None => &null,
                };
                let res = java::call_static_object(
                    CLASS,
                    "showToast",
                    "(Landroid/app/Activity;Ljava/lang/String;Ljava/lang/String;JLio/cloudwalkerlabs/speck/NativeCallback;Lio/cloudwalkerlabs/speck/NativeCallback;)Lio/cloudwalkerlabs/speck/SpeckDialogs$ToastHandle;",
                    &[
                        JValue::Object(activity.as_obj()),
                        JValue::Object(&j_msg),
                        JValue::Object(action_obj),
                        JValue::Long(duration_ms),
                        JValue::Object(on_action_obj),
                        JValue::Object(on_dismiss.as_obj()),
                    ],
                );
                env.delete_local_ref(j_msg);
                if let Some(s) = j_action {
                    env.delete_local_ref(s);
                }
                res
            });
            if let Some(handle) = handle {
                *active.borrow_mut() = Some(handle);
            }
        });
    }
}
