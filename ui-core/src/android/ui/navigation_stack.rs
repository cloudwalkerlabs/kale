use super::image::load_vector_drawable;
use super::layout::{
    ViewGroupLayout, attach, layout_view, measure_spec, measure_view, new_layout_view, resolve_size,
};
use crate::android::callback::new_callback;
use crate::android::{ACTIVITY, JavaObject, java};
use crate::widgets::{
    Color, LAYOUT_DIRECTION, LayoutDirection, NativeView, NavBarAction, NavBarLayoutInput,
    NavigationPlatform, NavigationStack, bind_routes, layout_nav_bar,
};
use jni::objects::{JObject, JValue};
use reactive_core::{SetupContext, Signal};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

const MATCH_PARENT: i32 = -1;
const VIEW_VISIBLE: i32 = 0;
const VIEW_GONE: i32 = 8;
const TITLE_TEXT_SIZE_SP: f32 = 18.0;
const WINDOW_LAYOUT_CLASS: &str = "io/cloudwalkerlabs/reactive/ReactiveWindowLayout";
const DIALOGS_CLASS: &str = "io/cloudwalkerlabs/reactive/ReactiveDialogs";

fn density(activity: &JavaObject) -> f32 {
    let mut env = java::env();
    env.with_local_frame(8, |env| -> jni::errors::Result<f32> {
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
    .unwrap_or(1.0)
}

fn dp(px_per_dp: f32, value: f32) -> i32 {
    (value * px_per_dp).round() as i32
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

fn frame_params(width: i32, height: i32) -> JavaObject {
    let mut env = java::env();
    let obj = env.new_object(
        "android/widget/FrameLayout$LayoutParams",
        "(II)V",
        &[JValue::Int(width), JValue::Int(height)],
    );
    let obj = java::check(&env, obj, "new FrameLayout.LayoutParams");
    let global = JavaObject::new(&env, &obj);
    let _ = env.delete_local_ref(obj);
    global
}

fn show_overflow_menu(anchor: &JavaObject, actions: &[NavBarAction]) {
    if actions.is_empty() {
        return;
    }
    let mut env = java::env();
    let _ = env.with_local_frame(16 + (actions.len() as i32) * 3, |env| {
        let str_class = env.find_class("java/lang/String")?;
        let cb_class = env.find_class("io/cloudwalkerlabs/reactive/NativeCallback")?;
        let labels = env.new_object_array(actions.len() as i32, str_class, JObject::null())?;
        let enabled = env.new_boolean_array(actions.len() as i32)?;
        let callbacks = env.new_object_array(actions.len() as i32, cb_class, JObject::null())?;
        let mut enabled_flags = Vec::with_capacity(actions.len());

        for (i, action) in actions.iter().enumerate() {
            let label = env.new_string(action.resolved_accessibility_label())?;
            env.set_object_array_element(&labels, i as i32, label)?;
            enabled_flags.push(u8::from(action.enabled.read()));
            let act = action.clone();
            let cb = new_callback(move || act.invoke());
            env.set_object_array_element(&callbacks, i as i32, cb.as_obj())?;
        }
        env.set_boolean_array_region(&enabled, 0, &enabled_flags)?;

        let class = env.find_class(DIALOGS_CLASS)?;
        env.call_static_method(
            class,
            "showPopupMenu",
            "(Landroid/view/View;[Ljava/lang/String;[Z[Lio/cloudwalkerlabs/reactive/NativeCallback;)V",
            &[
                JValue::Object(anchor.as_obj()),
                JValue::Object(&labels),
                JValue::Object(&enabled),
                JValue::Object(&callbacks),
            ],
        )?;
        Ok::<(), jni::errors::Error>(())
    });
}

struct NavBarLayout {
    px_per_dp: f32,
    back: Option<JavaObject>,
    leading: Vec<(JavaObject, NavBarAction)>,
    trailing: Vec<(JavaObject, NavBarAction)>,
    title: JavaObject,
    overflow_btn: JavaObject,
    overflow_actions: Rc<RefCell<Vec<NavBarAction>>>,
    rtl: Rc<Cell<bool>>,
}

impl NavBarLayout {
    fn measure_intrinsic(&self, view: &JavaObject, bar_h: i32) -> (i32, i32) {
        let w_spec = measure_spec::make(0, measure_spec::UNSPECIFIED);
        let h_spec = measure_spec::make(bar_h.max(0), measure_spec::AT_MOST);
        measure_view(view, w_spec, h_spec)
    }

    fn place_view(&self, view: &JavaObject, x: f32, width: f32, height: i32, bar_h: i32) {
        let w = width.round().max(0.0) as i32;
        let h = height.min(bar_h).max(0);
        let top = ((bar_h - h) / 2).max(0);
        let left = x.round() as i32;
        measure_view(
            view,
            measure_spec::make(w, measure_spec::EXACTLY),
            measure_spec::make(h, measure_spec::EXACTLY),
        );
        layout_view(view, left, top, left + w, top + h);
    }
}

impl ViewGroupLayout for NavBarLayout {
    fn measure(&self, width_spec: i32, height_spec: i32) -> (i32, i32) {
        let bar_h = dp(self.px_per_dp, 56.0);
        let w = resolve_size(0, width_spec);
        let h = resolve_size(bar_h, height_spec);
        (w, h)
    }

    fn layout(&self, width: i32, height: i32) {
        let bar_h = height.max(0);
        let inset = dp(self.px_per_dp, 4.0) as f32;
        let item_gap = dp(self.px_per_dp, 4.0) as f32;
        let group_gap = dp(self.px_per_dp, 8.0) as f32;
        let min_title = dp(self.px_per_dp, 48.0) as f32;

        let back_sz = self.back.as_ref().map(|v| self.measure_intrinsic(v, bar_h));
        let leading_sz: Vec<(i32, i32)> = self
            .leading
            .iter()
            .map(|(v, _)| self.measure_intrinsic(v, bar_h))
            .collect();
        let trailing_sz: Vec<(i32, i32)> = self
            .trailing
            .iter()
            .map(|(v, _)| self.measure_intrinsic(v, bar_h))
            .collect();
        let overflow_sz = self.measure_intrinsic(&self.overflow_btn, bar_h);
        let title_sz = self.measure_intrinsic(&self.title, bar_h);

        let leading_w: Vec<f32> = leading_sz.iter().map(|(w, _)| *w as f32).collect();
        let trailing_w: Vec<f32> = trailing_sz.iter().map(|(w, _)| *w as f32).collect();

        let placed = layout_nav_bar(NavBarLayoutInput {
            bar_width: width as f32,
            inset_x: inset,
            item_gap,
            group_gap,
            min_title_width: min_title,
            back_width: back_sz.map(|(w, _)| w as f32),
            leading_widths: &leading_w,
            trailing_widths: &trailing_w,
            overflow_width: overflow_sz.0 as f32,
            title_intrinsic_width: title_sz.0 as f32,
            center_title: false,
            rtl: self.rtl.get(),
        });

        if let (Some(back_v), Some(span), Some((_, bh))) = (&self.back, placed.back, back_sz) {
            back_v.call_void("setVisibility", "(I)V", &[JValue::Int(VIEW_VISIBLE)]);
            self.place_view(back_v, span.x, span.width, bh, bar_h);
        }

        for ((v, _), (span, &(_, ch))) in self
            .leading
            .iter()
            .zip(placed.leading.iter().zip(leading_sz.iter()))
        {
            if let Some(span) = span {
                v.call_void("setVisibility", "(I)V", &[JValue::Int(VIEW_VISIBLE)]);
                self.place_view(v, span.x, span.width, ch, bar_h);
            } else {
                v.call_void("setVisibility", "(I)V", &[JValue::Int(VIEW_GONE)]);
            }
        }

        for ((v, _), (span, &(_, ch))) in self
            .trailing
            .iter()
            .zip(placed.trailing.iter().zip(trailing_sz.iter()))
        {
            if let Some(span) = span {
                v.call_void("setVisibility", "(I)V", &[JValue::Int(VIEW_VISIBLE)]);
                self.place_view(v, span.x, span.width, ch, bar_h);
            } else {
                v.call_void("setVisibility", "(I)V", &[JValue::Int(VIEW_GONE)]);
            }
        }

        let mut overflow_list = Vec::new();
        for &idx in &placed.overflow_leading {
            overflow_list.push(self.leading[idx].1.clone());
        }
        for &idx in &placed.overflow_trailing {
            overflow_list.push(self.trailing[idx].1.clone());
        }
        *self.overflow_actions.borrow_mut() = overflow_list;

        if let Some(span) = placed.overflow {
            self.overflow_btn
                .call_void("setVisibility", "(I)V", &[JValue::Int(VIEW_VISIBLE)]);
            self.place_view(&self.overflow_btn, span.x, span.width, overflow_sz.1, bar_h);
        } else {
            self.overflow_btn
                .call_void("setVisibility", "(I)V", &[JValue::Int(VIEW_GONE)]);
        }

        if placed.title.width > 0.5 {
            self.title
                .call_void("setVisibility", "(I)V", &[JValue::Int(VIEW_VISIBLE)]);
            self.place_view(
                &self.title,
                placed.title.x,
                placed.title.width,
                title_sz.1,
                bar_h,
            );
        } else {
            self.title
                .call_void("setVisibility", "(I)V", &[JValue::Int(VIEW_GONE)]);
        }
    }
}

fn make_bar_button(
    route_ctx: &SetupContext,
    activity: &JavaObject,
    px_per_dp: f32,
    action: NavBarAction,
    bar_layout: JavaObject,
) -> JavaObject {
    let touch = dp(px_per_dp, 48.0);
    let pad = dp(px_per_dp, 12.0);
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
        btn.call_void("setMinimumWidth", "(I)V", &[JValue::Int(touch)]);
        btn.call_void("setMinimumHeight", "(I)V", &[JValue::Int(touch)]);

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
            bar_layout.call_void("requestLayout", "()V", &[]);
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
        btn.call_void("setMinHeight", "(I)V", &[JValue::Int(touch)]);
        btn.call_void("setMinimumHeight", "(I)V", &[JValue::Int(touch)]);

        let btn_for_title = btn.clone();
        let title = action.title.clone();
        route_ctx.create_effect(move |_, _| {
            btn_for_title.set_text("setText", &title.read());
            bar_layout.call_void("requestLayout", "()V", &[]);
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

fn make_overflow_button(
    route_ctx: &SetupContext,
    px_per_dp: f32,
    overflow_actions: Rc<RefCell<Vec<NavBarAction>>>,
) -> JavaObject {
    let touch = dp(px_per_dp, 48.0);
    let btn = super::new_view(route_ctx, "android/widget/Button");
    btn.call_void(
        "setBackground",
        "(Landroid/graphics/drawable/Drawable;)V",
        &[JValue::Object(&JObject::null())],
    );
    btn.call_void("setAllCaps", "(Z)V", &[JValue::Bool(0)]);
    btn.call_void("setMinWidth", "(I)V", &[JValue::Int(touch)]);
    btn.call_void("setMinimumWidth", "(I)V", &[JValue::Int(touch)]);
    btn.call_void("setMinHeight", "(I)V", &[JValue::Int(touch)]);
    btn.call_void("setMinimumHeight", "(I)V", &[JValue::Int(touch)]);
    btn.set_text("setText", "⋮");
    btn.set_text("setContentDescription", "More options");
    btn.call_void("setTextSize", "(F)V", &[JValue::Float(20.0)]);
    btn.call_void("setVisibility", "(I)V", &[JValue::Int(VIEW_GONE)]);

    let anchor = btn.clone();
    let callback = new_callback(move || {
        let actions = overflow_actions.borrow().clone();
        show_overflow_menu(&anchor, &actions);
    });
    btn.call_void(
        "setOnClickListener",
        "(Landroid/view/View$OnClickListener;)V",
        &[JValue::Object(callback.as_obj())],
    );
    route_ctx.on_cleanup(move || callback.call_void("release", "()V", &[]));
    btn
}

fn make_back_button(
    route_ctx: &SetupContext,
    px_per_dp: f32,
    on_back: impl Fn() + 'static,
) -> JavaObject {
    let touch = dp(px_per_dp, 48.0);
    let btn = super::new_view(route_ctx, "android/widget/Button");
    btn.call_void(
        "setBackground",
        "(Landroid/graphics/drawable/Drawable;)V",
        &[JValue::Object(&JObject::null())],
    );
    btn.call_void("setAllCaps", "(Z)V", &[JValue::Bool(0)]);
    btn.call_void("setMinWidth", "(I)V", &[JValue::Int(touch)]);
    btn.call_void("setMinimumWidth", "(I)V", &[JValue::Int(touch)]);
    btn.call_void("setMinHeight", "(I)V", &[JValue::Int(touch)]);
    btn.call_void("setMinimumHeight", "(I)V", &[JValue::Int(touch)]);
    btn.set_text("setText", "←");
    btn.set_text("setContentDescription", "Back");
    btn.call_void("setTextSize", "(F)V", &[JValue::Float(20.0)]);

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
                                let px_per_dp = density(&activity);

                                // Host both the Toolbar and the content page inside an
                                // inset-aware ReactiveWindowLayout so status-bar and cutout
                                // insets never cover the toolbar when the window is edge-to-edge,
                                // while the inner page host still reports content bounds below
                                // the toolbar and any remaining insets (e.g. IME) after rotation.
                                let inset_host = super::new_view(route_ctx, WINDOW_LAYOUT_CLASS);
                                inset_host.call_void(
                                    "connectPage",
                                    "(JZ)V",
                                    &[JValue::Long(0), JValue::Bool(edge_to_edge.into())],
                                );
                                {
                                    let inset_host = inset_host.clone();
                                    route_ctx.on_cleanup(move || {
                                        inset_host.call_void("disconnect", "()V", &[]);
                                    });
                                }

                                let page =
                                    super::new_view(route_ctx, "android/widget/LinearLayout");
                                page.call_void("setOrientation", "(I)V", &[JValue::Int(1)]);
                                let page_params = frame_params(MATCH_PARENT, MATCH_PARENT);
                                page.call_void(
                                    "setLayoutParams",
                                    "(Landroid/view/ViewGroup$LayoutParams;)V",
                                    &[JValue::Object(page_params.as_obj())],
                                );

                                let bar_h = dp(px_per_dp, 56.0);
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

                                let bar_layout = new_layout_view(route_ctx);
                                let bar_layout_params = linear_params(MATCH_PARENT, bar_h, 0.0);
                                bar_layout.call_void(
                                    "setLayoutParams",
                                    "(Landroid/view/ViewGroup$LayoutParams;)V",
                                    &[JValue::Object(bar_layout_params.as_obj())],
                                );

                                let back = if depth > 0 {
                                    let state = state.clone();
                                    let btn = make_back_button(route_ctx, px_per_dp, move || {
                                        state.pop();
                                    });
                                    bar_layout.call_void(
                                        "addView",
                                        "(Landroid/view/View;)V",
                                        &[JValue::Object(btn.as_obj())],
                                    );
                                    Some(btn)
                                } else {
                                    None
                                };

                                let mut leading_views = Vec::new();
                                for action in options.leading {
                                    let btn = make_bar_button(
                                        route_ctx,
                                        &activity,
                                        px_per_dp,
                                        action.clone(),
                                        bar_layout.clone(),
                                    );
                                    bar_layout.call_void(
                                        "addView",
                                        "(Landroid/view/View;)V",
                                        &[JValue::Object(btn.as_obj())],
                                    );
                                    leading_views.push((btn, action));
                                }

                                let title_view =
                                    super::new_view(route_ctx, "android/widget/TextView");
                                title_view.call_void(
                                    "setTextSize",
                                    "(F)V",
                                    &[JValue::Float(TITLE_TEXT_SIZE_SP)],
                                );
                                title_view.call_void("setSingleLine", "(Z)V", &[JValue::Bool(1)]);
                                let title_pad = dp(px_per_dp, 8.0);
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
                                {
                                    let title_view = title_view.clone();
                                    let bar_layout = bar_layout.clone();
                                    let title = options.title.clone();
                                    route_ctx.create_effect(move |_, _| {
                                        title_view.set_text("setText", &title.read());
                                        bar_layout.call_void("requestLayout", "()V", &[]);
                                    });
                                }
                                bar_layout.call_void(
                                    "addView",
                                    "(Landroid/view/View;)V",
                                    &[JValue::Object(title_view.as_obj())],
                                );

                                let mut trailing_views = Vec::new();
                                for action in options.trailing {
                                    let btn = make_bar_button(
                                        route_ctx,
                                        &activity,
                                        px_per_dp,
                                        action.clone(),
                                        bar_layout.clone(),
                                    );
                                    bar_layout.call_void(
                                        "addView",
                                        "(Landroid/view/View;)V",
                                        &[JValue::Object(btn.as_obj())],
                                    );
                                    trailing_views.push((btn, action));
                                }

                                let overflow_actions = Rc::new(RefCell::new(Vec::new()));
                                let overflow_btn = make_overflow_button(
                                    route_ctx,
                                    px_per_dp,
                                    overflow_actions.clone(),
                                );
                                bar_layout.call_void(
                                    "addView",
                                    "(Landroid/view/View;)V",
                                    &[JValue::Object(overflow_btn.as_obj())],
                                );

                                let rtl = Rc::new(Cell::new(false));
                                if let Some(direction) = route_ctx.use_context(&LAYOUT_DIRECTION) {
                                    let rtl_flag = rtl.clone();
                                    let back_for_dir = back.clone();
                                    let bar_layout = bar_layout.clone();
                                    route_ctx.create_effect(move |_, _| {
                                        let is_rtl = direction.read() == LayoutDirection::Rtl;
                                        rtl_flag.set(is_rtl);
                                        if let Some(back_btn) = &back_for_dir {
                                            back_btn.set_text(
                                                "setText",
                                                if is_rtl { "→" } else { "←" },
                                            );
                                        }
                                        bar_layout.call_void("requestLayout", "()V", &[]);
                                    });
                                }

                                attach(
                                    route_ctx,
                                    &bar_layout,
                                    Rc::new(NavBarLayout {
                                        px_per_dp,
                                        back,
                                        leading: leading_views,
                                        trailing: trailing_views,
                                        title: title_view,
                                        overflow_btn,
                                        overflow_actions,
                                        rtl,
                                    }),
                                );

                                toolbar.call_void(
                                    "addView",
                                    "(Landroid/view/View;)V",
                                    &[JValue::Object(bar_layout.as_obj())],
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
                                inset_host.call_void(
                                    "addView",
                                    "(Landroid/view/View;)V",
                                    &[JValue::Object(page.as_obj())],
                                );
                                inset_host
                            } else {
                                view
                            };

                            page_view.call_void("setVisibility", "(I)V", &[JValue::Int(VIEW_GONE)]);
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
                                    &[JValue::Int(if index == visible {
                                        VIEW_VISIBLE
                                    } else {
                                        VIEW_GONE
                                    })],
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
