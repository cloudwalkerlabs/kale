use super::image::load_vector_drawable;
use crate::android::callback::new_callback;
use crate::android::{ACTIVITY, JavaObject, java};
use crate::widgets::{
    Color, NativeView, NavBarAction, NavigationPlatform, NavigationStack, bind_routes,
};
use jni::objects::{JObject, JValue};
use reactive_core::{SetupContext, Signal};

const MATCH_PARENT: i32 = -1;
const WRAP_CONTENT: i32 = -2;
const GRAVITY_CENTER_VERTICAL: i32 = 0x10;
const COLOR_TEXT_SIZE_SP: f32 = 18.0;

fn dp(activity: &JavaObject, value: f32) -> i32 {
    let mut env = java::env();
    let density = env
        .with_local_frame(8, |env| -> jni::errors::Result<f32> {
            let res = env
                .call_method(
                    activity.as_obj(),
                    "getResources",
                    "()Landroid/content/res/Resources;",
                    &[],
                )?
                .l()?;
            let metrics = env
                .call_method(
                    &res,
                    "getDisplayMetrics",
                    "()Landroid/util/DisplayMetrics;",
                    &[],
                )?
                .l()?;
            env.get_field(&metrics, "density", "F")?.f()
        })
        .unwrap_or(1.0);
    (value * density).round() as i32
}

fn linear_params(width: i32, height: i32, weight: f32) -> JavaObject {
    let mut env = java::env();
    let obj = env.new_object(
        "android/widget/LinearLayout$LayoutParams",
        "(IIF)V",
        &[
            JValue::Int(width),
            JValue::Int(height),
            JValue::Float(weight),
        ],
    );
    let obj = java::check(&env, obj, "new LinearLayout.LayoutParams");
    let global = JavaObject::new(&env, &obj);
    let _ = env.delete_local_ref(obj);
    global
}

fn make_bar_button(
    route_ctx: &SetupContext,
    activity: &JavaObject,
    action: NavBarAction,
) -> JavaObject {
    let touch = dp(activity, 48.0);
    let pad = dp(activity, 12.0);
    let view = if let Some(icon) = action.icon.clone() {
        let btn = super::new_view(route_ctx, "android/widget/ImageButton");
        btn.call_void(
            "setBackground",
            "(Landroid/graphics/drawable/Drawable;)V",
            &[JValue::Object(&JObject::null())],
        );
        btn.call_void(
            "setPadding",
            "(IIII)V",
            &[
                JValue::Int(pad),
                JValue::Int(pad),
                JValue::Int(pad),
                JValue::Int(pad),
            ],
        );
        let params = linear_params(touch, touch, 0.0);
        btn.call_void(
            "setLayoutParams",
            "(Landroid/view/ViewGroup$LayoutParams;)V",
            &[JValue::Object(params.as_obj())],
        );

        let btn_for_icon = btn.clone();
        let activity = activity.clone();
        route_ctx.create_effect(move |_, _| {
            let asset = icon.read();
            if let Some(drawable) = load_vector_drawable(&activity, asset.name) {
                let tint = super::label::native_color(&btn_for_icon, Color::Label);
                drawable.call_void("setTint", "(I)V", &[JValue::Int(tint as i32)]);
                btn_for_icon.call_void(
                    "setImageDrawable",
                    "(Landroid/graphics/drawable/Drawable;)V",
                    &[JValue::Object(drawable.as_obj())],
                );
            }
        });
        btn
    } else {
        let btn = super::new_view(route_ctx, "android/widget/Button");
        btn.call_void(
            "setBackground",
            "(Landroid/graphics/drawable/Drawable;)V",
            &[JValue::Object(&JObject::null())],
        );
        btn.call_void("setAllCaps", "(Z)V", &[JValue::Bool(0)]);
        btn.call_void("setMinWidth", "(I)V", &[JValue::Int(touch)]);
        btn.call_void("setMinimumWidth", "(I)V", &[JValue::Int(touch)]);
        let params = linear_params(WRAP_CONTENT, touch, 0.0);
        btn.call_void(
            "setLayoutParams",
            "(Landroid/view/ViewGroup$LayoutParams;)V",
            &[JValue::Object(params.as_obj())],
        );

        let btn_for_title = btn.clone();
        let title = action.title.clone();
        route_ctx.create_effect(move |_, _| {
            btn_for_title.set_text("setText", &title.read());
        });
        btn
    };

    {
        let view_for_enabled = view.clone();
        let enabled = action.enabled.clone();
        route_ctx.create_effect(move |_, _| {
            let is_enabled = enabled.read();
            view_for_enabled.call_void("setEnabled", "(Z)V", &[JValue::Bool(is_enabled.into())]);
            view_for_enabled.call_void(
                "setAlpha",
                "(F)V",
                &[JValue::Float(if is_enabled { 1.0 } else { 0.38 })],
            );
        });
    }

    {
        let view_for_a11y = view.clone();
        let action_for_a11y = action.clone();
        route_ctx.create_effect(move |_, _| {
            let label = action_for_a11y.resolved_accessibility_label();
            view_for_a11y.set_text("setContentDescription", &label);
        });
    }

    let callback = new_callback(move || action.invoke());
    view.call_void(
        "setOnClickListener",
        "(Landroid/view/View$OnClickListener;)V",
        &[JValue::Object(callback.as_obj())],
    );
    route_ctx.on_cleanup(move || callback.call_void("release", "()V", &[]));

    view
}

fn make_back_button(
    route_ctx: &SetupContext,
    activity: &JavaObject,
    on_back: impl Fn() + 'static,
) -> JavaObject {
    let touch = dp(activity, 48.0);
    let btn = super::new_view(route_ctx, "android/widget/Button");
    btn.call_void(
        "setBackground",
        "(Landroid/graphics/drawable/Drawable;)V",
        &[JValue::Object(&JObject::null())],
    );
    btn.call_void("setAllCaps", "(Z)V", &[JValue::Bool(0)]);
    btn.call_void("setMinWidth", "(I)V", &[JValue::Int(touch)]);
    btn.call_void("setMinimumWidth", "(I)V", &[JValue::Int(touch)]);
    btn.set_text("setText", "←");
    btn.set_text("setContentDescription", "Back");
    btn.call_void("setTextSize", "(F)V", &[JValue::Float(20.0)]);
    let params = linear_params(WRAP_CONTENT, touch, 0.0);
    btn.call_void(
        "setLayoutParams",
        "(Landroid/view/ViewGroup$LayoutParams;)V",
        &[JValue::Object(params.as_obj())],
    );

    let callback = new_callback(on_back);
    btn.call_void(
        "setOnClickListener",
        "(Landroid/view/View$OnClickListener;)V",
        &[JValue::Object(callback.as_obj())],
    );
    route_ctx.on_cleanup(move || callback.call_void("release", "()V", &[]));
    btn
}

impl NavigationPlatform for super::platform::Android {
    fn mount_navigation<R: 'static>(ctx: &mut SetupContext, navigation: NavigationStack<Self, R>) {
        let modifier = navigation.view_modifier();
        let edge_to_edge = navigation.edge_to_edge;
        let has_options = navigation.has_route_options();
        NativeView::from_parts(
            move |ctx| {
                let frame = super::new_view(ctx, "android/widget/FrameLayout");
                let state = navigation.state.clone();
                crate::android::app::register_scoped_back_handler(ctx, {
                    let frame = frame.clone();
                    let state = state.clone();
                    move || {
                        frame
                            .call("isShown", "()Z", &[])
                            .z()
                            .expect("View.isShown returns boolean")
                            && state.pop().is_some()
                    }
                });
                bind_routes(
                    ctx,
                    navigation,
                    move |ctx, content| super::window::mount_page(ctx, edge_to_edge, content),
                    {
                        let frame = frame.clone();
                        let state = state.clone();
                        move |route_ctx, _route, depth, options, view| {
                            let page_view = if has_options {
                                let activity = route_ctx
                                    .use_context(&ACTIVITY)
                                    .expect("Android ACTIVITY context")
                                    .read();
                                let page =
                                    super::new_view(route_ctx, "android/widget/LinearLayout");
                                page.call_void("setOrientation", "(I)V", &[JValue::Int(1)]);

                                let bar_h = dp(&activity, 56.0);
                                let pad_x = dp(&activity, 4.0);
                                let toolbar = super::new_view(route_ctx, "android/widget/Toolbar");
                                toolbar.call_void(
                                    "setContentInsetsAbsolute",
                                    "(II)V",
                                    &[JValue::Int(0), JValue::Int(0)],
                                );
                                let toolbar_params = linear_params(MATCH_PARENT, bar_h, 0.0);
                                toolbar.call_void(
                                    "setLayoutParams",
                                    "(Landroid/view/ViewGroup$LayoutParams;)V",
                                    &[JValue::Object(toolbar_params.as_obj())],
                                );

                                let row = super::new_view(route_ctx, "android/widget/LinearLayout");
                                row.call_void("setOrientation", "(I)V", &[JValue::Int(0)]);
                                row.call_void(
                                    "setGravity",
                                    "(I)V",
                                    &[JValue::Int(GRAVITY_CENTER_VERTICAL)],
                                );
                                row.call_void(
                                    "setPadding",
                                    "(IIII)V",
                                    &[
                                        JValue::Int(pad_x),
                                        JValue::Int(0),
                                        JValue::Int(pad_x),
                                        JValue::Int(0),
                                    ],
                                );
                                let row_params = linear_params(MATCH_PARENT, MATCH_PARENT, 0.0);
                                row.call_void(
                                    "setLayoutParams",
                                    "(Landroid/view/ViewGroup$LayoutParams;)V",
                                    &[JValue::Object(row_params.as_obj())],
                                );

                                if depth > 0 {
                                    let state = state.clone();
                                    let back = make_back_button(route_ctx, &activity, move || {
                                        state.pop();
                                    });
                                    row.call_void(
                                        "addView",
                                        "(Landroid/view/View;)V",
                                        &[JValue::Object(back.as_obj())],
                                    );
                                }

                                for action in options.leading {
                                    let btn = make_bar_button(route_ctx, &activity, action);
                                    row.call_void(
                                        "addView",
                                        "(Landroid/view/View;)V",
                                        &[JValue::Object(btn.as_obj())],
                                    );
                                }

                                let title_view =
                                    super::new_view(route_ctx, "android/widget/TextView");
                                title_view.call_void(
                                    "setTextSize",
                                    "(F)V",
                                    &[JValue::Float(COLOR_TEXT_SIZE_SP)],
                                );
                                title_view.call_void("setSingleLine", "(Z)V", &[JValue::Bool(1)]);
                                let title_pad = dp(&activity, 12.0);
                                title_view.call_void(
                                    "setPadding",
                                    "(IIII)V",
                                    &[
                                        JValue::Int(title_pad),
                                        JValue::Int(0),
                                        JValue::Int(title_pad),
                                        JValue::Int(0),
                                    ],
                                );
                                let title_params = linear_params(0, WRAP_CONTENT, 1.0);
                                title_view.call_void(
                                    "setLayoutParams",
                                    "(Landroid/view/ViewGroup$LayoutParams;)V",
                                    &[JValue::Object(title_params.as_obj())],
                                );
                                {
                                    let title_view = title_view.clone();
                                    let title = options.title.clone();
                                    route_ctx.create_effect(move |_, _| {
                                        title_view.set_text("setText", &title.read());
                                    });
                                }
                                row.call_void(
                                    "addView",
                                    "(Landroid/view/View;)V",
                                    &[JValue::Object(title_view.as_obj())],
                                );

                                for action in options.trailing {
                                    let btn = make_bar_button(route_ctx, &activity, action);
                                    row.call_void(
                                        "addView",
                                        "(Landroid/view/View;)V",
                                        &[JValue::Object(btn.as_obj())],
                                    );
                                }

                                toolbar.call_void(
                                    "addView",
                                    "(Landroid/view/View;)V",
                                    &[JValue::Object(row.as_obj())],
                                );
                                page.call_void(
                                    "addView",
                                    "(Landroid/view/View;)V",
                                    &[JValue::Object(toolbar.as_obj())],
                                );

                                let content_params = linear_params(MATCH_PARENT, 0, 1.0);
                                view.call_void(
                                    "setLayoutParams",
                                    "(Landroid/view/ViewGroup$LayoutParams;)V",
                                    &[JValue::Object(content_params.as_obj())],
                                );
                                page.call_void(
                                    "addView",
                                    "(Landroid/view/View;)V",
                                    &[JValue::Object(view.as_obj())],
                                );
                                page
                            } else {
                                view
                            };

                            page_view.call_void("setVisibility", "(I)V", &[JValue::Int(8)]);
                            frame.call_void(
                                "addView",
                                "(Landroid/view/View;)V",
                                &[JValue::Object(page_view.as_obj())],
                            );
                            page_view
                        }
                    },
                    {
                        let frame = frame.clone();
                        move |pages, removed| {
                            for (_, view) in removed {
                                frame.call_void(
                                    "removeView",
                                    "(Landroid/view/View;)V",
                                    &[JValue::Object(view.as_obj())],
                                );
                            }
                            let visible = pages.len() - 1;
                            for (index, (_, view)) in pages.iter().enumerate() {
                                view.call_void(
                                    "setVisibility",
                                    "(I)V",
                                    &[JValue::Int(if index == visible { 0 } else { 8 })],
                                );
                            }
                        }
                    },
                );
                frame
            },
            |view| view,
            |_, _| {},
            modifier,
            &super::VIEW_REGISTRY_KEY,
        )
        .setup_in_component(ctx);
    }
}
