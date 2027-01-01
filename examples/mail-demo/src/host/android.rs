use std::cell::RefCell;
use std::rc::Rc;

use jni::JavaVM;
use jni::objects::JValue;
use kale::platform::android::{
    ACTIVITY, JavaObject, launch_intent, mount_pane, native_view, register_scoped_back_handler,
    register_scoped_click_listener,
};
use kale::prelude::*;
use kale::widgets::HostedView;

use crate::state::MailState;
use crate::views::{list_pane, reader_pane};

const MATCH_PARENT: i32 = -1;
const WRAP_CONTENT: i32 = -2;
const LINEAR_VERTICAL: i32 = 1;
const VIEW_VISIBLE: i32 = 0;
const VIEW_GONE: i32 = 8;

struct ReaderScreen {
    container: JavaObject,
    _hosted: HostedView<JavaObject>,
}

/// Hosts the exact shared `list_pane` and `reader_pane` in a native Android
/// `FrameLayout` + `Toolbar` navigation flow, using `#167`'s
/// `kale::platform::android::register_scoped_back_handler` for system Back.
///
/// Passing `--ez portable true` in the launch intent switches to the portable
/// host so reviewers can compare both variants in the same APK.
pub fn root_screen(ctx: &mut SetupContext, state: MailState) {
    // Use #167 for Android Back behavior: consume Back while the reader is
    // open (preserving `state.selected_id`), and fall through to Android's
    // native dispatcher when already on the inbox list.
    register_scoped_back_handler(ctx, {
        let state = state.clone();
        move || {
            if state.reader_open.read() {
                state.close_reader();
                true
            } else {
                false
            }
        }
    });

    let host = native_view(move |ctx| {
        let activity = ctx
            .use_context(&ACTIVITY)
            .expect("Android host must run under KaleActivity")
            .read();

        let container = JavaObject::construct(
            "android/widget/FrameLayout",
            "(Landroid/content/Context;)V",
            &[JValue::Object(activity.as_obj())],
        );

        let scope = ctx.scope();
        let parent = ctx.component_id();

        let list_host = mount_pane(&scope, parent, false, {
            let state = state.clone();
            move |child_ctx: &mut SetupContext| {
                child_ctx.child(list_pane(state, true, None));
            }
        });
        let list_view = list_host.view();
        if let Some(view) = &list_view {
            add_frame_child(&container, view);
        }

        let active_reader: Rc<RefCell<Option<ReaderScreen>>> = Rc::new(RefCell::new(None));
        {
            let container = container.clone();
            let activity = activity.clone();
            let list_view = list_view.clone();
            let active_reader = active_reader.clone();
            let state = state.clone();
            let scope = scope.clone();
            ctx.create_effect(move |_, _| {
                let open = state.reader_open.read();
                let currently_open = active_reader.borrow().is_some();
                if open && !currently_open {
                    let screen = mount_reader_screen(&scope, parent, &activity, state.clone());
                    add_frame_child(&container, &screen.container);
                    if let Some(list) = &list_view {
                        set_visibility(list, VIEW_GONE);
                    }
                    *active_reader.borrow_mut() = Some(screen);
                } else if !open && currently_open {
                    if let Some(screen) = active_reader.borrow_mut().take() {
                        remove_view(&container, &screen.container);
                        drop(screen);
                    }
                    if let Some(list) = &list_view {
                        set_visibility(list, VIEW_VISIBLE);
                    }
                }
            });
        }

        let container_for_cleanup = container.clone();
        let list_for_cleanup = list_view.clone();
        ctx.on_cleanup(move || {
            if let Some(screen) = active_reader.borrow_mut().take() {
                remove_view(&container_for_cleanup, &screen.container);
                drop(screen);
            }
            if let Some(list) = &list_for_cleanup {
                remove_view(&container_for_cleanup, list);
            }
            drop(list_host);
        });

        container
    });

    ctx.child(host);
}

fn mount_reader_screen(
    scope: &kale::core::ReactiveScope,
    parent: kale::core::ComponentId,
    activity: &JavaObject,
    state: MailState,
) -> ReaderScreen {
    let layout = JavaObject::construct(
        "android/widget/LinearLayout",
        "(Landroid/content/Context;)V",
        &[JValue::Object(activity.as_obj())],
    );
    layout.call_void("setOrientation", "(I)V", &[JValue::Int(LINEAR_VERTICAL)]);

    // Native Android Toolbar whose title reacts to shared MailState signals.
    let toolbar = JavaObject::construct(
        "android/widget/Toolbar",
        "(Landroid/content/Context;)V",
        &[JValue::Object(activity.as_obj())],
    );
    let toolbar_params = JavaObject::construct(
        "android/widget/LinearLayout$LayoutParams",
        "(II)V",
        &[JValue::Int(MATCH_PARENT), JValue::Int(WRAP_CONTENT)],
    );
    layout.call_void(
        "addView",
        "(Landroid/view/View;Landroid/view/ViewGroup$LayoutParams;)V",
        &[
            JValue::Object(toolbar.as_obj()),
            JValue::Object(toolbar_params.as_obj()),
        ],
    );

    set_navigation_icon(activity, &toolbar);
    toolbar.set_text("setNavigationContentDescription", "Back to message list");
    let hosted = mount_pane(scope, parent, false, move |child_ctx: &mut SetupContext| {
        let back = state.clone();
        register_scoped_click_listener(
            child_ctx,
            &toolbar,
            "setNavigationOnClickListener",
            move || back.close_reader(),
        );

        child_ctx.child(reader_pane(state.clone()));
        child_ctx.create_effect(move |_, _| {
            let title = state
                .selected_message()
                .map(|m| m.subject.to_string())
                .unwrap_or_else(|| "Message".to_string());
            toolbar.set_text("setTitle", &title);
        });
    });

    if let Some(reader_view) = hosted.view() {
        let content_params = JavaObject::construct(
            "android/widget/LinearLayout$LayoutParams",
            "(IIF)V",
            &[
                JValue::Int(MATCH_PARENT),
                JValue::Int(0),
                JValue::Float(1.0),
            ],
        );
        layout.call_void(
            "addView",
            "(Landroid/view/View;Landroid/view/ViewGroup$LayoutParams;)V",
            &[
                JValue::Object(reader_view.as_obj()),
                JValue::Object(content_params.as_obj()),
            ],
        );
    }

    ReaderScreen {
        container: layout,
        _hosted: hosted,
    }
}

fn set_navigation_icon(activity: &JavaObject, toolbar: &JavaObject) {
    JavaVM::singleton()
        .expect("JavaVM initialised")
        .with_local_frame(8, |env| {
            let result: jni::errors::Result<()> = (|| {
                let up = env
                    .get_static_field(
                        jni::jni_str!("android/R$attr"),
                        jni::jni_str!("homeAsUpIndicator"),
                        jni::jni_sig!("I"),
                    )?
                    .i()?;
                let attrs = env.new_int_array(1)?;
                attrs.set_region(env, 0, &[up])?;
                let styled = activity
                    .try_call(
                        env,
                        "obtainStyledAttributes",
                        "([I)Landroid/content/res/TypedArray;",
                        &[JValue::Object(&attrs)],
                    )?
                    .l()?;
                let icon = env.call_method(
                    &styled,
                    jni::jni_str!("getDrawable"),
                    jni::jni_sig!("(I)Landroid/graphics/drawable/Drawable;"),
                    &[JValue::Int(0)],
                );
                if matches!(icon, Err(jni::errors::Error::JavaException)) {
                    env.exception_describe();
                    env.exception_clear();
                }
                let recycled =
                    env.call_method(&styled, jni::jni_str!("recycle"), jni::jni_sig!("()V"), &[]);
                if matches!(recycled, Err(jni::errors::Error::JavaException)) {
                    env.exception_describe();
                    env.exception_clear();
                }
                let icon = icon?.l()?;
                recycled?;
                toolbar.try_call(
                    env,
                    "setNavigationIcon",
                    "(Landroid/graphics/drawable/Drawable;)V",
                    &[JValue::Object(&icon)],
                )?;
                Ok(())
            })();
            if env.exception_check() {
                env.exception_describe();
                env.exception_clear();
            }
            result
        })
        .expect("Android toolbar navigation icon");
}

fn add_frame_child(container: &JavaObject, child: &JavaObject) {
    let params = JavaObject::construct(
        "android/widget/FrameLayout$LayoutParams",
        "(II)V",
        &[JValue::Int(MATCH_PARENT), JValue::Int(MATCH_PARENT)],
    );
    container.call_void(
        "addView",
        "(Landroid/view/View;Landroid/view/ViewGroup$LayoutParams;)V",
        &[
            JValue::Object(child.as_obj()),
            JValue::Object(params.as_obj()),
        ],
    );
}

fn remove_view(container: &JavaObject, child: &JavaObject) {
    container.call_void(
        "removeView",
        "(Landroid/view/View;)V",
        &[JValue::Object(child.as_obj())],
    );
}

fn set_visibility(view: &JavaObject, visibility: i32) {
    view.call_void("setVisibility", "(I)V", &[JValue::Int(visibility)]);
}

pub(super) fn intent_requests_portable(ctx: &SetupContext) -> bool {
    let Some(intent) = launch_intent(ctx) else {
        return false;
    };
    JavaVM::singleton()
        .expect("JavaVM initialised")
        .with_top_local_frame(|env| {
            let key = env.new_string("portable")?;
            let value = intent
                .try_call(
                    env,
                    "getBooleanExtra",
                    "(Ljava/lang/String;Z)Z",
                    &[JValue::Object(&key), JValue::Bool(false)],
                )?
                .z()?;
            Ok::<_, jni::errors::Error>(value)
        })
        .unwrap_or(false)
}
