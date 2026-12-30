use super::ButtonView;
use super::image::load_vector_drawable;
use super::layout::request_layout;
use crate::Prop;
use crate::android::callback::new_callback;
use crate::android::{ACTIVITY, JavaObject};
use crate::widgets::{
    self, ButtonRole, COLOR_SCHEME, Color, Modifier, NativeView, VectorAsset, WithModifier,
    button_icon_size, use_theme,
};
use jni::objects::{JObject, JValue};
use kale_core::{Component, SetupContext, Signal};

const BUTTON_ICON_DP: f32 = 18.0;

type Setup = Box<dyn FnOnce(&mut SetupContext, &ButtonView)>;

pub struct Button {
    setup: Vec<Setup>,
    view: NativeView<JavaObject, ButtonView>,
    title: Box<dyn Signal<Value = String>>,
    icon: Option<Box<dyn Signal<Value = VectorAsset>>>,
    role: ButtonRole,
    accent: Option<Box<dyn Signal<Value = Color>>>,
}

impl Button {
    /// Binds a property on the live button. The initial setter runs before
    /// role and accent styling and before combined title and icon setup.
    /// Later widget updates can overwrite properties they also manage.
    pub fn bind<FrameworkType: 'static, ValueType: 'static>(
        mut self,
        prop: Prop<FrameworkType, ButtonView, ValueType>,
        value: impl Signal<Value = ValueType> + 'static,
    ) -> Self {
        self.view = self.view.bind(prop, value);
        self
    }

    /// Runs once per mount on the UI thread, after the initial bindings,
    /// content and styling. Callbacks run in registration order on the same
    /// button used by `bind`. Clone the handle if needed for reactive bindings
    /// or [`SetupContext::on_cleanup`] listener removal.
    pub fn on_setup(
        mut self,
        setup: impl FnOnce(&mut SetupContext, &ButtonView) + 'static,
    ) -> Self {
        self.setup.push(Box::new(setup));
        self
    }
}

pub static PROP_TITLE: Prop<Button, ButtonView, String> = Prop::new(|view, title| {
    view.set_text("setText", &title);
    request_layout(&view.0);
});

pub static PROP_ENABLED: Prop<Button, ButtonView, bool> =
    Prop::new(|view, enabled| view.call_void("setEnabled", "(Z)V", &[JValue::Bool(enabled)]));

const SET_ON_CLICK: &str = "setOnClickListener";
const SET_ON_CLICK_SIG: &str = "(Landroid/view/View$OnClickListener;)V";

fn density(activity: &JavaObject) -> f32 {
    jni::JavaVM::singleton()
        .expect("JavaVM initialised")
        .with_local_frame(8, |env| -> jni::errors::Result<f32> {
            let res = env
                .call_method(
                    activity.as_obj(),
                    jni::jni_str!("getResources"),
                    jni::jni_sig!("()Landroid/content/res/Resources;"),
                    &[],
                )?
                .l()?;
            let metrics = env
                .call_method(
                    &res,
                    jni::jni_str!("getDisplayMetrics"),
                    jni::jni_sig!("()Landroid/util/DisplayMetrics;"),
                    &[],
                )?
                .l()?;
            env.get_field(&metrics, jni::jni_str!("density"), jni::jni_sig!("F"))?
                .f()
        })
        .unwrap_or(1.0)
}

fn dp(px_per_dp: f32, value: f32) -> i32 {
    (value * px_per_dp).round() as i32
}

fn sync_compound_tint_from_text_colors(button: &ButtonView) {
    let _ = jni::JavaVM::singleton()
        .expect("JavaVM initialised")
        .with_local_frame(8, |env| -> jni::errors::Result<()> {
            let colors = env
                .call_method(
                    button.as_obj(),
                    jni::jni_str!("getTextColors"),
                    jni::jni_sig!("()Landroid/content/res/ColorStateList;"),
                    &[],
                )?
                .l()?;
            if !colors.is_null() {
                let _ = env.call_method(
                    button.as_obj(),
                    jni::jni_str!("setCompoundDrawableTintList"),
                    jni::jni_sig!("(Landroid/content/res/ColorStateList;)V"),
                    &[JValue::Object(&colors)],
                )?;
            }
            Ok(())
        });
}

fn apply_compound_icon(
    button: &ButtonView,
    activity: &JavaObject,
    px_per_dp: f32,
    asset: VectorAsset,
    has_title: bool,
) {
    let _ = jni::JavaVM::singleton()
        .expect("JavaVM initialised")
        .with_local_frame(12, |env| -> jni::errors::Result<()> {
            if let Some(drawable) = load_vector_drawable(activity, asset.name) {
                let mutated = env
                    .call_method(
                        drawable.as_obj(),
                        jni::jni_str!("mutate"),
                        jni::jni_sig!("()Landroid/graphics/drawable/Drawable;"),
                        &[],
                    )?
                    .l()?;
                let target = if mutated.is_null() {
                    drawable.as_obj()
                } else {
                    &mutated
                };
                let (w_dp, h_dp) = button_icon_size(asset, BUTTON_ICON_DP);
                let w_px = dp(px_per_dp, w_dp).max(1);
                let h_px = dp(px_per_dp, h_dp).max(1);
                let _ = env.call_method(
                    target,
                    jni::jni_str!("setBounds"),
                    jni::jni_sig!("(IIII)V"),
                    &[
                        JValue::Int(0),
                        JValue::Int(0),
                        JValue::Int(w_px),
                        JValue::Int(h_px),
                    ],
                )?;
                let null = JObject::null();
                let _ = env.call_method(
                    button.as_obj(),
                    jni::jni_str!("setCompoundDrawablesRelative"),
                    jni::jni_sig!(
                        "(Landroid/graphics/drawable/Drawable;Landroid/graphics/drawable/Drawable;Landroid/graphics/drawable/Drawable;Landroid/graphics/drawable/Drawable;)V"
                    ),
                    &[
                        JValue::Object(target),
                        JValue::Object(&null),
                        JValue::Object(&null),
                        JValue::Object(&null),
                    ],
                )?;
                let gap = if has_title { dp(px_per_dp, 8.0) } else { 0 };
                let _ = env.call_method(
                    button.as_obj(),
                    jni::jni_str!("setCompoundDrawablePadding"),
                    jni::jni_sig!("(I)V"),
                    &[JValue::Int(gap)],
                )?;
            } else {
                let null = JObject::null();
                let _ = env.call_method(
                    button.as_obj(),
                    jni::jni_str!("setCompoundDrawablesRelative"),
                    jni::jni_sig!(
                        "(Landroid/graphics/drawable/Drawable;Landroid/graphics/drawable/Drawable;Landroid/graphics/drawable/Drawable;Landroid/graphics/drawable/Drawable;)V"
                    ),
                    &[
                        JValue::Object(&null),
                        JValue::Object(&null),
                        JValue::Object(&null),
                        JValue::Object(&null),
                    ],
                )?;
                let _ = env.call_method(
                    button.as_obj(),
                    jni::jni_str!("setCompoundDrawablePadding"),
                    jni::jni_sig!("(I)V"),
                    &[JValue::Int(0)],
                )?;
            }
            Ok(())
        });
}

fn apply_primary_accent(view: &ButtonView, color: Color) {
    let bg = super::label::native_color(view, color);
    let fg = super::label::native_color(view, crate::widgets::contrasting_foreground(color));
    super::label::apply_color_state_list(view, "setBackgroundTintList", bg, 0.38);
    super::label::apply_color_state_list(view, "setTextColor", fg, 0.55);
    super::label::apply_color_state_list(view, "setCompoundDrawableTintList", fg, 0.55);
}

impl WithModifier for Button {
    fn modifier(mut self, modifier: Modifier) -> Self {
        self.view = self.view.modifier(modifier);
        self
    }
}

impl Component for Button {
    fn setup(self: Box<Self>, ctx: &mut SetupContext) {
        let Self {
            setup,
            view,
            title,
            icon,
            role,
            accent,
        } = *self;
        let (view, icon) = match icon {
            Some(icon) => (view, Some((title, icon))),
            None => (view.bind_first(PROP_TITLE, title), None),
        };
        let button = view.setup_in_component(ctx);
        let mut uses_custom_accent = false;
        match role {
            ButtonRole::Primary => {
                if let Some(accent) = accent {
                    uses_custom_accent = true;
                    let button = button.clone();
                    ctx.create_effect(move |_, _| {
                        apply_primary_accent(&button, accent.read());
                    });
                } else if let Some(theme) = use_theme(ctx) {
                    uses_custom_accent = true;
                    let button = button.clone();
                    ctx.create_effect(move |_, _| {
                        apply_primary_accent(&button, theme.read().colors.accent);
                    });
                } else {
                    let color = super::label::semantic_color(&button, "colorAccent", 0xff0067c0);
                    super::label::apply_color_state_list(
                        &button,
                        "setBackgroundTintList",
                        color,
                        0.38,
                    );
                }
            }
            ButtonRole::Destructive => {
                let color = super::label::semantic_color(&button, "colorError", 0xffb3261e);
                super::label::apply_color_state_list(&button, "setBackgroundTintList", color, 0.38);
            }
            ButtonRole::Plain => {
                button.call_void(
                    "setBackground",
                    "(Landroid/graphics/drawable/Drawable;)V",
                    &[JValue::Object(&JObject::null())],
                );
            }
            ButtonRole::Default => {}
        }

        if let Some((title, icon)) = icon {
            let activity = ctx.use_context(&ACTIVITY);
            let color_scheme = ctx.use_context(&COLOR_SCHEME);
            let px_per_dp = activity.as_ref().map(|a| density(&a.read())).unwrap_or(1.0);
            let orig_min_width = button.call_int("getMinWidth");
            let orig_minimum_width = button.call_int("getMinimumWidth");
            let orig_pad_start = button.call_int("getPaddingStart");
            let orig_pad_top = button.call_int("getPaddingTop");
            let orig_pad_end = button.call_int("getPaddingEnd");
            let orig_pad_bottom = button.call_int("getPaddingBottom");
            let compact_min = dp(px_per_dp, 44.0);
            let compact_pad_x = dp(px_per_dp, 12.0);
            let button_for_content = button.clone();
            ctx.create_effect(move |_, _| {
                let text = title.read();
                let asset = icon.read();
                if let Some(scheme) = color_scheme.as_ref() {
                    let _ = scheme.read();
                }
                let has_title = !text.is_empty();
                button_for_content.set_text("setText", &text);
                if has_title {
                    button_for_content.call_void(
                        "setMinWidth",
                        "(I)V",
                        &[JValue::Int(orig_min_width)],
                    );
                    button_for_content.call_void(
                        "setMinimumWidth",
                        "(I)V",
                        &[JValue::Int(orig_minimum_width)],
                    );
                    button_for_content.call_void(
                        "setPaddingRelative",
                        "(IIII)V",
                        &[
                            JValue::Int(orig_pad_start),
                            JValue::Int(orig_pad_top),
                            JValue::Int(orig_pad_end),
                            JValue::Int(orig_pad_bottom),
                        ],
                    );
                } else {
                    button_for_content.call_void(
                        "setMinWidth",
                        "(I)V",
                        &[JValue::Int(compact_min)],
                    );
                    button_for_content.call_void(
                        "setMinimumWidth",
                        "(I)V",
                        &[JValue::Int(compact_min)],
                    );
                    button_for_content.call_void(
                        "setPaddingRelative",
                        "(IIII)V",
                        &[
                            JValue::Int(compact_pad_x),
                            JValue::Int(orig_pad_top),
                            JValue::Int(compact_pad_x),
                            JValue::Int(orig_pad_bottom),
                        ],
                    );
                }
                if let Some(activity) = activity.as_ref() {
                    apply_compound_icon(
                        &button_for_content,
                        &activity.read(),
                        px_per_dp,
                        asset,
                        has_title,
                    );
                }
                if !uses_custom_accent {
                    sync_compound_tint_from_text_colors(&button_for_content);
                }
                request_layout(&button_for_content.0);
            });
        }
        if !setup.is_empty() {
            for callback in setup {
                callback(ctx, &button);
            }
            request_layout(&button.0);
        }
    }
}

impl widgets::Button for Button {
    fn new(title: impl Signal<Value = String> + 'static, on_click: impl Fn() + 'static) -> Self {
        Self {
            setup: Vec::new(),
            view: crate::android::native_view(move |ctx| {
                let button = ButtonView(super::new_view(ctx, "android/widget/Button"));
                let listener = new_callback(on_click);
                button.call_void(
                    SET_ON_CLICK,
                    SET_ON_CLICK_SIG,
                    &[JValue::Object(listener.as_obj())],
                );

                let button_ = button.clone();
                ctx.on_cleanup(move || {
                    button_.call_void(
                        SET_ON_CLICK,
                        SET_ON_CLICK_SIG,
                        &[JValue::Object(&JObject::null())],
                    );
                    listener.call_void("release", "()V", &[]);
                });
                button
            }),
            title: Box::new(title),
            icon: None,
            role: ButtonRole::Default,
            accent: None,
        }
    }

    fn icon(mut self, asset: impl Signal<Value = VectorAsset> + 'static) -> Self {
        self.icon = Some(Box::new(asset));
        self
    }

    fn role(mut self, role: ButtonRole) -> Self {
        self.role = role;
        self
    }

    fn accent(mut self, color: impl Signal<Value = Color> + 'static) -> Self {
        self.accent = Some(Box::new(color));
        self
    }

    fn enabled(mut self, value: impl Signal<Value = bool> + 'static) -> Self {
        self.view = self.view.bind(PROP_ENABLED, value);
        self
    }
}
