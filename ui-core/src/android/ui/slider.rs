//! `Slider` as an `android.widget.SeekBar`. User changes reach `on_change`
//! through a `NativeCallback`; the value and range props set it from the app.

use super::{SeekBarView, VIEW_REGISTRY_KEY};
use crate::Prop;
use crate::android::callback::new_callback;
use crate::widgets::{self, COLOR_SCHEME, Color, NativeView};
use jni::objects::{JObject, JValue};
use kale_core::Signal;
use std::ops::Range;

pub type Slider = NativeView<crate::android::JavaObject, SeekBarView>;

static PROP_VALUE: Prop<Slider, SeekBarView, usize> =
    Prop::new(|view, value| view.call_void("setProgress", "(I)V", &[JValue::Int(to_int(value))]));

static PROP_RANGE: Prop<Slider, SeekBarView, Range<usize>> = Prop::new(|view, range| {
    // Widen first, so the new bounds are never rejected for crossing the
    // old ones.
    view.call_void("setMin", "(I)V", &[JValue::Int(0)]);
    view.call_void("setMax", "(I)V", &[JValue::Int(to_int(range.end))]);
    view.call_void("setMin", "(I)V", &[JValue::Int(to_int(range.start))]);
});

static PROP_ACCENT: Prop<Slider, SeekBarView, Color> = Prop::new(|view, color| {
    let argb = super::label::native_color(&view.0, color);
    super::label::apply_color_state_list(&view.0, "setProgressTintList", argb, 0.38);
    super::label::apply_color_state_list(&view.0, "setThumbTintList", argb, 0.38);
});

fn to_int(value: usize) -> i32 {
    value.min(i32::MAX as usize) as i32
}

const SET_LISTENER: &str = "setOnSeekBarChangeListener";
const SET_LISTENER_SIG: &str = "(Landroid/widget/SeekBar$OnSeekBarChangeListener;)V";

impl widgets::Slider for Slider {
    fn new(
        value: impl Signal<Value = usize> + 'static,
        range: impl Signal<Value = Range<usize>> + 'static,
        on_change: impl Fn(usize) + 'static,
    ) -> Self {
        NativeView::from_parts(
            move |ctx| {
                let seek_bar = SeekBarView(super::new_view(ctx, "android/widget/SeekBar"));
                let listener = new_callback({
                    let seek_bar = seek_bar.clone();
                    move || on_change(seek_bar.call_int("getProgress").max(0) as usize)
                });
                seek_bar.call_void(
                    SET_LISTENER,
                    SET_LISTENER_SIG,
                    &[JValue::Object(listener.as_obj())],
                );

                let seek_bar_ = seek_bar.clone();
                ctx.on_cleanup(move || {
                    seek_bar_.call_void(
                        SET_LISTENER,
                        SET_LISTENER_SIG,
                        &[JValue::Object(&JObject::null())],
                    );
                    listener.call_void("release", "()V", &[]);
                });
                seek_bar
            },
            Into::into,
            |_, _| {},
            Default::default(),
            &VIEW_REGISTRY_KEY,
        )
        // Range first, so the initial value is not clamped to the default 0..100.
        .bind(PROP_RANGE, range)
        .bind(PROP_VALUE, value)
        .bind_theme_default("accent", |view, ctx, theme| {
            let scheme = ctx.use_context(&COLOR_SCHEME);
            PROP_ACCENT.bind(ctx, view, move || {
                let _ = scheme.as_ref().map(Signal::read);
                theme.read().colors.accent
            });
        })
    }

    fn accent(self, color: impl Signal<Value = Color> + 'static) -> Self {
        self.bind_keyed("accent", move |view, ctx| {
            let scheme = ctx.use_context(&COLOR_SCHEME);
            PROP_ACCENT.bind(ctx, view, move || {
                let _ = scheme.as_ref().map(Signal::read);
                color.read()
            });
        })
    }
}
