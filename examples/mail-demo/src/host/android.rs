use std::cell::RefCell;
use std::rc::Rc;

use jni::JavaVM;
use jni::objects::JValue;
use kale::platform::android::{
    ACTIVITY, JavaObject, launch_intent, native_view, register_scoped_back_handler,
};
use kale::prelude::*;
use kale::widgets::HostedView;

use crate::portable;
use crate::state::MailState;
use crate::views::{column, fill, list_pane, reader_pane, row};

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
    if intent_requests_portable(ctx) {
        crate::force_portable_mode();
        portable::portable_screen(ctx, state);
        return;
    }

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

        let registry_key = <DefaultPlatform as Platform>::native_view_registry_key();
        let scope = ctx.scope();
        let parent = ctx.component_id();

        let list_host = HostedView::new(&scope, parent, registry_key, {
            let state = state.clone();
            move |child_ctx| {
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
                    let screen =
                        mount_reader_screen(&scope, parent, registry_key, &activity, state.clone());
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
    registry_key: &'static kale::core::ContextKey<
        Rc<dyn kale::widgets::NativeViewRegistry<JavaObject>>,
    >,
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

    let toolbar_for_effect = toolbar.clone();
    let hosted = HostedView::new(scope, parent, registry_key, move |child_ctx| {
        {
            let state = state.clone();
            let toolbar = toolbar_for_effect.clone();
            child_ctx.create_effect(move |_, _| {
                let title = state
                    .selected_message()
                    .map(|m| m.subject.to_string())
                    .unwrap_or_else(|| "Message".to_string());
                set_toolbar_title(&toolbar, &title);
            });
        }

        let state_for_back = state.clone();
        let state_for_reader = state;
        child_ctx.child(
            column(0)
                .with_child(move |_| {
                    row(8)
                        .modifier(Modifier::new().paddings(EdgeInsets::symmetric(12, 6)))
                        .with_child(move |_| {
                            Button::new("← Back to Inbox", move || {
                                state_for_back.close_reader();
                            })
                        })
                })
                .with_child(|_| Divider::new(DividerOrientation::Horizontal))
                .with_child(move |layout| reader_pane(state_for_reader).modifier(fill(&layout))),
        );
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

fn set_toolbar_title(toolbar: &JavaObject, title: &str) {
    let _ = JavaVM::singleton()
        .expect("JavaVM initialised")
        .with_top_local_frame(|env| {
            let jtitle = env.new_string(title)?;
            toolbar.call(
                env,
                "setTitle",
                "(Ljava/lang/CharSequence;)V",
                &[JValue::Object(&jtitle)],
            );
            Ok::<_, jni::errors::Error>(())
        });
}

fn intent_requests_portable(ctx: &SetupContext) -> bool {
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
