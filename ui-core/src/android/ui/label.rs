use super::TextView;
use crate::Prop;
use crate::android::JavaObject;
use crate::widgets::{
    self, Color, FontFamily, FontWeight, HorizontalAlignment, LAYOUT_DIRECTION, LayoutDirection,
    NativeView, RichLabel, RichText, TextAlignment,
};
use jni::objects::JValue;
use kale_core::Signal;
use std::cell::Cell;
use std::ops::Deref;
use std::rc::Rc;

struct FontState {
    weight: Cell<FontWeight>,
    family: Cell<FontFamily>,
}

impl FontState {
    fn new() -> Self {
        Self {
            weight: Cell::new(FontWeight::Regular),
            family: Cell::new(FontFamily::System),
        }
    }
}

#[derive(Clone)]
pub struct NativeLabel {
    view: TextView,
    font: Rc<FontState>,
}

impl NativeLabel {
    fn new(view: TextView) -> Self {
        Self {
            view,
            font: Rc::new(FontState::new()),
        }
    }

    fn apply_typeface(&self) {
        apply_typeface(&self.view, self.font.weight.get(), self.font.family.get());
    }
}

impl Deref for NativeLabel {
    type Target = TextView;

    fn deref(&self) -> &Self::Target {
        &self.view
    }
}

pub type Label = NativeView<JavaObject, NativeLabel>;

pub static PROP_TEXT: Prop<Label, NativeLabel, String> =
    Prop::new(|view, text| view.set_text("setText", &text));

/// Size in `sp`, so the user's font scale is respected.
pub static PROP_FONT_SIZE: Prop<Label, NativeLabel, f64> =
    Prop::new(|view, size| view.call_void("setTextSize", "(F)V", &[JValue::Float(size as f32)]));

/// One of the `View.TEXT_ALIGNMENT_*` constants.
pub static PROP_TEXT_ALIGNMENT: Prop<Label, NativeLabel, i32> = Prop::new(|view, alignment| {
    view.call_void("setTextAlignment", "(I)V", &[JValue::Int(alignment)])
});

const TEXT_ALIGNMENT_GRAVITY: i32 = 1;

const GRAVITY_TOP: i32 = 0x30;
const GRAVITY_CENTER_HORIZONTAL: i32 = 0x01;
const GRAVITY_LEFT: i32 = 0x03;
const GRAVITY_RIGHT: i32 = 0x05;

// `TEXT_ALIGNMENT_GRAVITY` makes `Gravity` the single source of truth for both
// single-line and multiline text layout (even if a theme or parent sets
// `textAlignment`), and physical `LEFT`/`RIGHT` follow `LAYOUT_DIRECTION`
// regardless of whether the app manifest sets `android:supportsRtl="true"`.
static PROP_ALIGNMENT: Prop<Label, NativeLabel, HorizontalAlignment> =
    Prop::new(|view, alignment| {
        let horizontal_gravity = match alignment {
            HorizontalAlignment::Left => GRAVITY_LEFT,
            HorizontalAlignment::Center => GRAVITY_CENTER_HORIZONTAL,
            HorizontalAlignment::Right => GRAVITY_RIGHT,
        };
        view.call_void(
            "setTextAlignment",
            "(I)V",
            &[JValue::Int(TEXT_ALIGNMENT_GRAVITY)],
        );
        view.call_void(
            "setGravity",
            "(I)V",
            &[JValue::Int(GRAVITY_TOP | horizontal_gravity)],
        );
    });

static PROP_COLOR: Prop<Label, NativeLabel, Color> = Prop::new(|view, color| {
    view.call_void(
        "setTextColor",
        "(I)V",
        &[JValue::Int(native_color(view, color) as i32)],
    );
});

static PROP_MAX_LINES: Prop<Label, NativeLabel, Option<usize>> = Prop::new(|view, lines| {
    use jni::objects::JObject;
    crate::android::java::with_env(|env| {
        let truncate = if lines.is_some() {
            let value = env
                .get_static_field(
                    jni::jni_str!("android/text/TextUtils$TruncateAt"),
                    jni::jni_str!("END"),
                    jni::jni_sig!("Landroid/text/TextUtils$TruncateAt;"),
                )
                .and_then(|value| value.l());
            crate::android::java::check(env, value, "trailing ellipsis")
        } else {
            JObject::null()
        };
        view.call_void(
            "setMaxLines",
            "(I)V",
            &[JValue::Int(lines.map_or(i32::MAX, |lines| {
                lines.clamp(1, i32::MAX as usize) as i32
            }))],
        );
        view.call_void(
            "setEllipsize",
            "(Landroid/text/TextUtils$TruncateAt;)V",
            &[JValue::Object(&truncate)],
        );
        env.delete_local_ref(truncate);
    })
});

pub(super) fn apply_typeface(view: &JavaObject, weight: FontWeight, family: FontFamily) {
    use crate::android::java::{check, with_env};
    use jni::objects::JObject;
    with_env(|env| {
        let base = match family {
            FontFamily::System => JObject::null(),
            FontFamily::Monospace => {
                let value = env
                    .get_static_field(
                        jni::jni_str!("android/graphics/Typeface"),
                        jni::jni_str!("MONOSPACE"),
                        jni::jni_sig!("Landroid/graphics/Typeface;"),
                    )
                    .and_then(|value| value.l());
                check(env, value, "Typeface.MONOSPACE")
            }
        };
        let version = env
            .get_static_field(
                jni::jni_str!("android/os/Build$VERSION"),
                jni::jni_str!("SDK_INT"),
                jni::jni_sig!("I"),
            )
            .and_then(|value| value.i());
        if check(env, version, "Android SDK version") < 28 {
            view.call_void(
                "setTypeface",
                "(Landroid/graphics/Typeface;I)V",
                &[
                    JValue::Object(&base),
                    JValue::Int(i32::from(matches!(
                        weight,
                        FontWeight::Semibold | FontWeight::Bold
                    ))),
                ],
            );
            env.delete_local_ref(base);
            return;
        }
        let typeface = env
            .call_static_method(
                jni::jni_str!("android/graphics/Typeface"),
                jni::jni_str!("create"),
                jni::jni_sig!("(Landroid/graphics/Typeface;IZ)Landroid/graphics/Typeface;"),
                &[
                    JValue::Object(&base),
                    JValue::Int(weight as i32),
                    JValue::Bool(false),
                ],
            )
            .and_then(|value| value.l());
        let typeface = check(env, typeface, "create font with weight");
        view.call_void(
            "setTypeface",
            "(Landroid/graphics/Typeface;)V",
            &[JValue::Object(&typeface)],
        );
        env.delete_local_ref(typeface);
        env.delete_local_ref(base);
    })
}

static PROP_WEIGHT: Prop<Label, NativeLabel, FontWeight> = Prop::new(|view, weight| {
    view.font.weight.set(weight);
    view.apply_typeface();
});

static PROP_FONT_FAMILY: Prop<Label, NativeLabel, FontFamily> = Prop::new(|view, family| {
    view.font.family.set(family);
    view.apply_typeface();
});

static PROP_SELECTABLE: Prop<Label, NativeLabel, bool> = Prop::new(|view, selectable| {
    view.call_void("setTextIsSelectable", "(Z)V", &[JValue::Bool(selectable)]);
    // Prevent an enclosing ScrollView from jumping to the TextView's edge when
    // a tall selectable label gains touch focus to start a text selection.
    view.call_void("setRevealOnFocusHint", "(Z)V", &[JValue::Bool(!selectable)]);
});

impl RichLabel for Label {
    fn rich(text: impl Signal<Value = RichText> + 'static) -> Self {
        base_label_from(|ctx| {
            let activity = super::activity(ctx);
            crate::android::java::with_env_checked("KaleRichLabel.<init>", |env| {
                use crate::android::bindings::KaleRichLabel;
                use crate::android::java::app_binding;
                use jni::refs::IntoAuto;
                let binding = app_binding::<KaleRichLabel>(env)?;
                let obj = binding.new(env, activity.as_obj())?.auto();
                Ok(JavaObject::new(env, &obj))
            })
        })
        .bind_setup(move |view, ctx| {
            let scheme = ctx.use_context(&widgets::COLOR_SCHEME);
            PROP_RICH_TEXT.bind_if_changed(ctx, view, move || {
                (text.read(), scheme.as_ref().map(Signal::read))
            });
        })
    }
}

static PROP_RICH_TEXT: Prop<Label, NativeLabel, (RichText, Option<widgets::ColorScheme>)> =
    Prop::new(|view, (content, _)| {
        use crate::android::bindings::KaleRichLabel;
        use crate::android::java::{app_binding, with_env_checked};
        use jni::refs::IntoAuto;
        let text = content.text();
        let mut encoded = Vec::with_capacity(content.runs().len() * 5);
        let mut last_end = 0;
        let mut offset = 0;
        for run in content.runs() {
            offset += text[last_end..run.range.start].encode_utf16().count();
            let start = offset;
            offset += text[run.range.clone()].encode_utf16().count();
            last_end = run.range.end;
            let style = run.style;
            let flags = i32::from(style.italic)
                | (i32::from(style.underline) << 1)
                | (i32::from(style.color.is_some()) << 2);
            encoded.extend([
                start as i32,
                offset as i32,
                style.weight.map_or(0, |weight| weight as i32),
                flags,
                style
                    .color
                    .map_or(0, |color| native_color(view, color) as i32),
            ]);
        }
        with_env_checked("KaleRichLabel.setRichText", |env| {
            let string = env.new_string(text)?.auto();
            let runs = env.new_int_array(encoded.len())?.auto();
            runs.set_region(env, 0, &encoded)?;
            let binding = app_binding::<KaleRichLabel>(env)?;
            binding
                .bind(env, view.as_obj())?
                .setRichText(env, &string, &runs)
        });
    });

impl widgets::Label for Label {
    fn status(status: impl Signal<Value = crate::widgets::StatusText> + 'static) -> Self {
        base_label_from(|ctx| {
            let activity = super::activity(ctx);
            crate::android::java::with_env_checked("KaleStatusLabel.<init>", |env| {
                use crate::android::bindings::KaleStatusLabel;
                use crate::android::java::app_binding;
                use jni::refs::IntoAuto;
                let binding = app_binding::<KaleStatusLabel>(env)?;
                let obj = binding.new(env, activity.as_obj())?.auto();
                Ok(JavaObject::new(env, &obj))
            })
        })
        .bind_setup(move |view, ctx| {
            crate::widgets::accessibility::observe_status(ctx, status, move |text| {
                crate::android::java::with_env_checked("KaleStatusLabel.setStatusText", |env| {
                    use crate::android::bindings::KaleStatusLabel;
                    use crate::android::java::app_binding;
                    use jni::refs::IntoAuto;
                    let binding = app_binding::<KaleStatusLabel>(env)?;
                    let jstr = env.new_string(&text)?.auto();
                    binding.bind(env, view.as_obj())?.setStatusText(env, &jstr)
                });
            });
        })
    }

    fn new(text: impl Signal<Value = String> + 'static) -> Self {
        base_label_from(|ctx| super::new_view(ctx, "android/widget/TextView")).bind(PROP_TEXT, text)
    }

    fn color(self, color: impl Signal<Value = Color> + 'static) -> Self {
        self.bind_keyed("color", move |view, ctx| {
            PROP_COLOR.bind(ctx, view, color);
        })
    }

    fn max_lines(self, lines: impl Signal<Value = Option<usize>> + 'static) -> Self {
        self.bind(PROP_MAX_LINES, lines)
    }

    fn font_weight(self, weight: impl Signal<Value = FontWeight> + 'static) -> Self {
        self.bind_keyed("font_weight", move |view, ctx| {
            PROP_WEIGHT.bind_if_changed(ctx, view, weight);
        })
    }

    fn font_size(self, size: impl Signal<Value = f64> + 'static) -> Self {
        self.bind_keyed("font_size", move |view, ctx| {
            PROP_FONT_SIZE.bind_if_changed(ctx, view, size);
        })
    }

    fn font_family(self, family: impl Signal<Value = FontFamily> + 'static) -> Self {
        self.bind_keyed("font_family", move |view, ctx| {
            PROP_FONT_FAMILY.bind_if_changed(ctx, view, family);
        })
    }

    fn alignment(self, alignment: impl Signal<Value = TextAlignment> + 'static) -> Self {
        self.bind_keyed("alignment", move |view, ctx| {
            let direction = ctx.use_context(&LAYOUT_DIRECTION);
            PROP_ALIGNMENT.bind_if_changed(ctx, view, move || {
                let dir = direction
                    .as_ref()
                    .map_or(LayoutDirection::Ltr, |dir| dir.read());
                alignment.read().resolve(dir)
            });
        })
    }

    fn selectable(self, selectable: impl Signal<Value = bool> + 'static) -> Self {
        self.bind_keyed("selectable", move |view, ctx| {
            PROP_SELECTABLE.bind_if_changed(ctx, view, selectable);
        })
    }
}

fn base_label_from(
    create: impl FnOnce(&mut kale_core::SetupContext) -> JavaObject + 'static,
) -> Label {
    NativeView::from_parts(
        move |ctx| NativeLabel::new(TextView(create(ctx))),
        |n| n.view.into(),
        |_, _| {},
        Default::default(),
        &super::VIEW_REGISTRY_KEY,
    )
    .bind_keyed("alignment", |view, ctx| {
        let direction = ctx.use_context(&LAYOUT_DIRECTION);
        PROP_ALIGNMENT.bind_if_changed(ctx, view, move || {
            let dir = direction
                .as_ref()
                .map_or(LayoutDirection::Ltr, |dir| dir.read());
            TextAlignment::Leading.resolve(dir)
        });
    })
    .bind_theme_default("color", |view, ctx, theme| {
        PROP_COLOR.bind(ctx, view, move || theme.read().colors.text_primary);
    })
    .bind_theme_default("font_size", |view, ctx, theme| {
        PROP_FONT_SIZE.bind_if_changed(ctx, view, move || theme.read().typography.body.font_size);
    })
    .bind_theme_default("font_weight", |view, ctx, theme| {
        PROP_WEIGHT.bind_if_changed(ctx, view, move || theme.read().typography.body.font_weight);
    })
    .bind_theme_default("font_family", |view, ctx, theme| {
        PROP_FONT_FAMILY
            .bind_if_changed(ctx, view, move || theme.read().typography.body.font_family);
    })
}

pub(super) fn semantic_color(view: &JavaObject, attribute: &str, fallback: u32) -> u32 {
    use crate::android::java::{check, with_env};
    with_env(|env| {
        let attr = env
            .get_static_field(
                jni::jni_str!("android/R$attr"),
                jni::strings::JNIString::new(attribute),
                jni::jni_sig!("I"),
            )
            .and_then(|value| value.i());
        let attr = check(env, attr, attribute);
        let attrs = env.new_int_array(1);
        let attrs = check(env, attrs, "color attribute array");
        check(
            env,
            attrs.set_region(env, 0, &[attr]),
            "set color attribute",
        );
        let context = view
            .call(env, "getContext", "()Landroid/content/Context;", &[])
            .l()
            .expect("view context");
        let typed = env
            .call_method(
                &context,
                jni::jni_str!("obtainStyledAttributes"),
                jni::jni_sig!("([I)Landroid/content/res/TypedArray;"),
                &[JValue::Object(&attrs)],
            )
            .and_then(|typed| typed.l());
        let typed = check(env, typed, "obtain color attributes");
        let value = env
            .call_method(
                &typed,
                jni::jni_str!("getColor"),
                jni::jni_sig!("(II)I"),
                &[JValue::Int(0), JValue::Int(fallback as i32)],
            )
            .and_then(|value| value.i());
        let value = check(env, value, "read themed color");
        let recycled = env.call_method(&typed, jni::jni_str!("recycle"), jni::jni_sig!("()V"), &[]);
        check(env, recycled, "recycle color attributes");
        for object in [context, typed, attrs.into()] {
            env.delete_local_ref(object);
        }
        value as u32
    })
}

pub(super) fn native_color(view: &JavaObject, color: Color) -> u32 {
    match color {
        Color::Label => semantic_color(view, "textColorPrimary", 0xff000000),
        Color::SecondaryLabel => semantic_color(view, "textColorSecondary", 0xff606060),
        Color::Background => semantic_color(view, "colorBackground", 0xffffffff),
        Color::SecondaryBackground => semantic_color(view, "colorBackgroundFloating", 0xfff6f6f6),
        Color::Accent | Color::Selection => semantic_color(view, "colorAccent", 0xff0067c0),
        Color::OnAccent | Color::OnSelection => {
            let [_, r, g, b] = native_color(view, Color::Accent).to_be_bytes();
            let channel = |value| f32::from(value) / 255.0;
            if crate::widgets::prefers_black_foreground(channel(r), channel(g), channel(b)) {
                0xff000000
            } else {
                0xffffffff
            }
        }
        Color::InverseSurface => native_color(view, Color::Label) | 0xff000000,
        Color::Destructive => semantic_color(view, "colorError", 0xffb3261e),
        Color::Separator => semantic_color(view, "colorControlNormal", 0xff808080),
        Color::Rgba { .. } => {
            let [r, g, b, a] = color.rgba8().unwrap();
            u32::from_be_bytes([a, r, g, b])
        }
    }
}

/// Builds a two-state Android `ColorStateList` with a dimmed disabled state
/// (`-android.R.attr.state_enabled`) and a full-alpha default state.
pub(super) fn apply_color_state_list(
    view: &JavaObject,
    method: &str,
    argb: u32,
    disabled_alpha_scale: f32,
) {
    use crate::android::java::{check, with_env};
    use jni::objects::JObject;

    let [a, r, g, b] = argb.to_be_bytes();
    let disabled_a = ((f32::from(a)) * disabled_alpha_scale)
        .round()
        .clamp(0.0, 255.0) as u8;
    let disabled_argb = u32::from_be_bytes([disabled_a, r, g, b]);

    with_env(|env| {
        let state_enabled = env
            .get_static_field(
                jni::jni_str!("android/R$attr"),
                jni::jni_str!("state_enabled"),
                jni::jni_sig!("I"),
            )
            .and_then(|v| v.i());
        let state_enabled = check(env, state_enabled, "android.R.attr.state_enabled");

        let disabled_row = env.new_int_array(1);
        let disabled_row = check(env, disabled_row, "disabled state row");
        check(
            env,
            disabled_row.set_region(env, 0, &[-state_enabled]),
            "set disabled state",
        );
        let default_row = env.new_int_array(0);
        let default_row = check(env, default_row, "default state row");
        let states = env.new_object_array(2, jni::jni_str!("[I"), JObject::null());
        let states = check(env, states, "state matrix");
        let res = states.set_element(env, 0, &disabled_row);
        check(env, res, "set disabled state row");
        let res = states.set_element(env, 1, &default_row);
        check(env, res, "set default state row");

        let colors = env.new_int_array(2);
        let colors = check(env, colors, "state colors");
        let res = colors.set_region(env, 0, &[disabled_argb as i32, argb as i32]);
        check(env, res, "set state colors");

        let list = env.new_object(
            jni::jni_str!("android/content/res/ColorStateList"),
            jni::jni_sig!("([[I[I)V"),
            &[JValue::Object(&states), JValue::Object(&colors)],
        );
        let list = check(env, list, "ColorStateList");
        view.call_void(
            method,
            "(Landroid/content/res/ColorStateList;)V",
            &[JValue::Object(&list)],
        );
        for obj in [
            list,
            colors.into(),
            states.into(),
            default_row.into(),
            disabled_row.into(),
        ] {
            env.delete_local_ref(obj);
        }
    })
}
