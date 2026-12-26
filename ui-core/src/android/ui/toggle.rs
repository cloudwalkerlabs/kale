use crate::Prop;
use crate::android::{JavaObject, callback::new_callback};
use crate::widgets::{self, COLOR_SCHEME, Color, NativeView};
use jni::objects::{JObject, JValue};
use kale_core::Signal;
use std::cell::Cell;
use std::rc::Rc;

#[derive(Clone)]
pub struct SwitchView(JavaObject);

pub type Toggle = NativeView<JavaObject, SwitchView>;

static ENABLED: Prop<Toggle, SwitchView, bool> = Prop::new(|view, enabled| {
    view.0
        .call_void("setEnabled", "(Z)V", &[JValue::Bool(enabled)])
});

static ACCENT: Prop<Toggle, SwitchView, Color> = Prop::new(|view, color| {
    apply_switch_accent(view, color);
});

fn with_alpha_scale(argb: u32, scale: f32) -> u32 {
    let [a, r, g, b] = argb.to_be_bytes();
    let scaled_a = (f32::from(a) * scale).round().clamp(0.0, 255.0) as u8;
    u32::from_be_bytes([scaled_a, r, g, b])
}

fn apply_switch_tint_list(
    view: &JavaObject,
    method: &str,
    disabled_checked: u32,
    disabled_unchecked: u32,
    checked: u32,
    unchecked: u32,
) {
    use crate::android::java::{check, with_env};

    with_env(|env| {
        let state_enabled = env
            .get_static_field(
                jni::jni_str!("android/R$attr"),
                jni::jni_str!("state_enabled"),
                jni::jni_sig!("I"),
            )
            .and_then(|v| v.i());
        let state_enabled = check(env, state_enabled, "android.R.attr.state_enabled");
        let state_checked = env
            .get_static_field(
                jni::jni_str!("android/R$attr"),
                jni::jni_str!("state_checked"),
                jni::jni_sig!("I"),
            )
            .and_then(|v| v.i());
        let state_checked = check(env, state_checked, "android.R.attr.state_checked");

        let row0 = env.new_int_array(2);
        let row0 = check(env, row0, "disabled checked state row");
        let res = row0.set_region(env, 0, &[-state_enabled, state_checked]);
        check(env, res, "set disabled checked state");

        let row1 = env.new_int_array(1);
        let row1 = check(env, row1, "disabled unchecked state row");
        let res = row1.set_region(env, 0, &[-state_enabled]);
        check(env, res, "set disabled unchecked state");

        let row2 = env.new_int_array(1);
        let row2 = check(env, row2, "checked state row");
        let res = row2.set_region(env, 0, &[state_checked]);
        check(env, res, "set checked state");

        let row3 = env.new_int_array(0);
        let row3 = check(env, row3, "default state row");

        let states = env.new_object_array(4, jni::jni_str!("[I"), JObject::null());
        let states = check(env, states, "switch state matrix");
        for (idx, row) in [&row0, &row1, &row2, &row3].into_iter().enumerate() {
            let res = states.set_element(env, idx, row);
            check(env, res, "set switch state row");
        }

        let colors = env.new_int_array(4);
        let colors = check(env, colors, "switch state colors");
        let res = colors.set_region(
            env,
            0,
            &[
                disabled_checked as i32,
                disabled_unchecked as i32,
                checked as i32,
                unchecked as i32,
            ],
        );
        check(env, res, "set switch state colors");

        let list = env.new_object(
            jni::jni_str!("android/content/res/ColorStateList"),
            jni::jni_sig!("([[I[I)V"),
            &[JValue::Object(&states), JValue::Object(&colors)],
        );
        let list = check(env, list, "switch ColorStateList");
        view.call_void(
            method,
            "(Landroid/content/res/ColorStateList;)V",
            &[JValue::Object(&list)],
        );
        for obj in [
            list,
            colors.into(),
            states.into(),
            row3.into(),
            row2.into(),
            row1.into(),
            row0.into(),
        ] {
            env.delete_local_ref(obj);
        }
    });
}

fn apply_switch_accent(view: &SwitchView, color: Color) {
    let accent = super::label::native_color(&view.0, color);
    let control_normal = super::label::semantic_color(&view.0, "colorControlNormal", 0xff808080);

    let thumb_checked = accent;
    let thumb_disabled_checked = with_alpha_scale(accent, 0.38);
    let thumb_unchecked = 0xffececec;
    let thumb_disabled_unchecked = with_alpha_scale(thumb_unchecked, 0.38);

    let track_checked = with_alpha_scale(accent, 0.48);
    let track_disabled_checked = with_alpha_scale(accent, 0.20);
    let track_unchecked = with_alpha_scale(control_normal, 0.32);
    let track_disabled_unchecked = with_alpha_scale(control_normal, 0.16);

    apply_switch_tint_list(
        &view.0,
        "setThumbTintList",
        thumb_disabled_checked,
        thumb_disabled_unchecked,
        thumb_checked,
        thumb_unchecked,
    );
    apply_switch_tint_list(
        &view.0,
        "setTrackTintList",
        track_disabled_checked,
        track_disabled_unchecked,
        track_checked,
        track_unchecked,
    );
}

const LISTENER: &str = "setOnCheckedChangeListener";
const LISTENER_SIG: &str = "(Landroid/widget/CompoundButton$OnCheckedChangeListener;)V";

impl widgets::Toggle for Toggle {
    fn new(
        checked: impl Signal<Value = bool> + 'static,
        on_change: impl Fn(bool) + 'static,
    ) -> Self {
        NativeView::from_parts(
            move |ctx| {
                let view = super::new_view(ctx, "android/widget/Switch");
                let updating = Rc::new(Cell::new(false));
                let callback = new_callback({
                    let view = view.clone();
                    let updating = updating.clone();
                    move || {
                        if !updating.get() {
                            on_change(view.call_bool("isChecked"));
                        }
                    }
                });
                view.call_void(LISTENER, LISTENER_SIG, &[JValue::Object(callback.as_obj())]);
                let cleanup_view = view.clone();
                ctx.on_cleanup(move || {
                    cleanup_view.call_void(
                        LISTENER,
                        LISTENER_SIG,
                        &[JValue::Object(&JObject::null())],
                    );
                    callback.call_void("release", "()V", &[]);
                });
                let current = view.clone();
                ctx.create_effect(move |_, _| {
                    let checked = checked.read();
                    let was_updating = updating.replace(true);
                    current.call_void("setChecked", "(Z)V", &[JValue::Bool(checked)]);
                    updating.set(was_updating);
                });
                SwitchView(view)
            },
            |view| view.0,
            |_, _| {},
            Default::default(),
            &super::VIEW_REGISTRY_KEY,
        )
        .bind_theme_default("accent", |view, ctx, theme| {
            let scheme = ctx.use_context(&COLOR_SCHEME);
            ACCENT.bind(ctx, view, move || {
                let _ = scheme.as_ref().map(Signal::read);
                theme.read().colors.accent
            });
        })
    }

    fn enabled(self, enabled: impl Signal<Value = bool> + 'static) -> Self {
        self.bind(ENABLED, enabled)
    }

    fn accent(self, color: impl Signal<Value = Color> + 'static) -> Self {
        self.bind_keyed("accent", move |view, ctx| {
            let scheme = ctx.use_context(&COLOR_SCHEME);
            ACCENT.bind(ctx, view, move || {
                let _ = scheme.as_ref().map(Signal::read);
                color.read()
            });
        })
    }
}
