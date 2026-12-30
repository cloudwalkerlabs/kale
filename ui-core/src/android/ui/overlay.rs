use crate::android::bindings::{KaleDialogs, ToastHandle};
use crate::android::callback::{self, new_callback, release_callback};
use crate::android::{JavaObject, java};
use crate::widgets::{
    Alert, AlertActionRole, AlertPlatform, ContextMenu, ContextMenuPlatform, HostedView,
    NativeView, Sheet, SheetPlatform, ToastHost, ToastPlatform, bind_sheet, row_content,
};
use jni::Env;
use jni::objects::{JObject, JString};
use jni::refs::IntoAuto;
use kale_core::{SetupContext, Signal};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

fn new_string_array<'a>(
    env: &mut Env<'a>,
    items: &[String],
) -> jni::errors::Result<jni::objects::JObjectArray<'a>> {
    let string_class = env.find_class(jni::jni_str!("java/lang/String"))?.auto();
    let array = env.new_object_array(items.len() as i32, &*string_class, JObject::null())?;
    for (index, text) in items.iter().enumerate() {
        let jstr = env.new_string(text)?.auto();
        array.set_element(env, index, &*jstr)?;
    }
    Ok(array)
}

fn new_callback_array<'a>(
    env: &mut Env<'a>,
    callbacks: &[JavaObject],
) -> jni::errors::Result<jni::objects::JObjectArray<'a>> {
    let cb_binding = callback::binding(env);
    let cb_class = cb_binding.class(env)?;
    let array = env.new_object_array(callbacks.len() as i32, &*cb_class, JObject::null())?;
    for (index, cb) in callbacks.iter().enumerate() {
        array.set_element(env, index, cb.as_obj())?;
    }
    Ok(array)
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
            release_callback(cb);
        }
        release_callback(&self.on_dismiss);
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

                let dialog = java::with_env_checked("KaleDialogs.showAlert", |env| {
                    let dialogs = java::app_binding::<KaleDialogs>(env)?;
                    let j_title = env.new_string(title.read())?.auto();
                    let j_message = env.new_string(message.read())?.auto();
                    let j_labels = new_string_array(env, &labels)?.auto();
                    let j_roles = env.new_int_array(roles.len())?.auto();
                    j_roles.set_region(env, 0, &roles)?;
                    let j_callbacks = new_callback_array(env, &callbacks)?.auto();
                    let dialog = dialogs
                        .showAlert(
                            env,
                            activity.as_obj(),
                            &j_title,
                            &j_message,
                            &j_labels,
                            &j_roles,
                            &j_callbacks,
                            on_dismiss.as_obj(),
                        )?
                        .and_then(|obj| JavaObject::from_local(env, obj))
                        .expect("showAlert returned null");
                    Ok(dialog)
                });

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
                let dialog = java::with_env_checked("KaleDialogs.showSheet", |env| {
                    let dialogs = java::app_binding::<KaleDialogs>(env)?;
                    Ok(dialogs
                        .showSheet(
                            env,
                            activity.as_obj(),
                            view.as_obj(),
                            peek_height_dp,
                            start_expanded,
                            draggable,
                            on_dismiss.as_obj(),
                        )?
                        .and_then(|obj| JavaObject::from_local(env, obj))
                        .expect("showSheet returned null"))
                });
                AndroidSheetHandle {
                    dialog,
                    on_dismiss,
                    dismissed,
                }
            },
            |handle| {
                handle.dismissed.set(true);
                handle.dialog.call_void("dismiss", "()V", &[]);
                release_callback(&handle.on_dismiss);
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
                java::with_env_checked("KaleDialogs.attachContextMenu", |env| {
                    let dialogs = java::app_binding::<KaleDialogs>(env)?;
                    let j_labels = new_string_array(env, &labels)?.auto();
                    let j_callbacks = new_callback_array(env, &callbacks)?.auto();
                    dialogs.attachContextMenu(env, view.as_obj(), &j_labels, &j_callbacks)
                });
                ctx.on_cleanup(move || {
                    for cb in callbacks {
                        release_callback(&cb);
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

fn dismiss_toast(handle: &JavaObject) {
    java::with_env_checked("ToastHandle.dismiss", |env| {
        let binding = java::app_binding::<ToastHandle>(env)?;
        binding.bind(env, handle.as_obj())?.dismiss(env)
    });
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
                    dismiss_toast(&handle);
                }
            }
        });

        ctx.create_effect(move |_, _| {
            if let Some(prev) = active.borrow_mut().take() {
                dismiss_toast(&prev);
            }
            let Some(item) = current.read() else {
                return;
            };
            let toast_id = item.id;
            let duration_ms = item
                .toast
                .duration
                .as_duration()
                .as_millis()
                .min(i64::MAX as u128) as i64;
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

            let handle = java::with_env_checked("KaleDialogs.showToast", |env| {
                let dialogs = java::app_binding::<KaleDialogs>(env)?;
                let j_msg = env.new_string(&item.toast.message)?.auto();
                let j_action = item
                    .toast
                    .action
                    .as_ref()
                    .map(|a| env.new_string(&a.label).map(IntoAuto::auto))
                    .transpose()?;
                let null_str = JString::null();
                let action_str = j_action.as_deref().unwrap_or(&null_str);
                let null_obj = JObject::null();
                let on_action_obj = on_action.as_ref().map_or(&null_obj, JavaObject::as_obj);
                Ok(dialogs
                    .showToast(
                        env,
                        activity.as_obj(),
                        &j_msg,
                        action_str,
                        duration_ms,
                        on_action_obj,
                        on_dismiss.as_obj(),
                    )?
                    .and_then(|obj| JavaObject::from_local(env, obj)))
            });
            if let Some(handle) = handle {
                *active.borrow_mut() = Some(handle);
            }
        });
    }
}
