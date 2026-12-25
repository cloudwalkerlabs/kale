//! `ProgressIndicator` as an `android.widget.ProgressBar`: horizontal and
//! determinate for a bar (value in percent, 0–100, as on the other
//! backends), the default indeterminate circle for a spinner.

use super::{ProgressBarView, VIEW_REGISTRY_KEY};
use crate::Prop;
use crate::android::JavaObject;
use crate::widgets::{self, COLOR_SCHEME, Color, Modifier, NativeView, WithModifier};
use jni::objects::{JObject, JValue};
use kale_core::{Component, SetupContext, Signal};

/// `android.R.attr.progressBarStyleHorizontal`
const PROGRESS_BAR_STYLE_HORIZONTAL: i32 = 0x0101_0078;

pub enum ProgressIndicator {
    Bar(NativeView<JavaObject, ProgressBarView>),
    Spinner(NativeView<JavaObject, ProgressBarView>),
}

static PROP_PROGRESS: Prop<ProgressIndicator, ProgressBarView, usize> = Prop::new(|view, value| {
    view.call_void("setProgress", "(I)V", &[JValue::Int(value.min(100) as i32)])
});

static PROP_BAR_COLOR: Prop<ProgressIndicator, ProgressBarView, Color> =
    Prop::new(|view, color| {
        let argb = super::label::native_color(&view.0, color);
        super::label::apply_color_state_list(&view.0, "setProgressTintList", argb, 0.38);
    });

static PROP_SPINNER_COLOR: Prop<ProgressIndicator, ProgressBarView, Color> =
    Prop::new(|view, color| {
        let argb = super::label::native_color(&view.0, color);
        super::label::apply_color_state_list(&view.0, "setIndeterminateTintList", argb, 0.38);
    });

impl widgets::ProgressIndicator for ProgressIndicator {
    fn new_bar(value: impl Signal<Value = usize> + 'static) -> Self {
        Self::Bar(
            NativeView::from_parts(
                |ctx| {
                    let bar = ProgressBarView(JavaObject::construct(
                        "android/widget/ProgressBar",
                        "(Landroid/content/Context;Landroid/util/AttributeSet;I)V",
                        &[
                            JValue::Object(super::activity(ctx).as_obj()),
                            JValue::Object(&JObject::null()),
                            JValue::Int(PROGRESS_BAR_STYLE_HORIZONTAL),
                        ],
                    ));
                    bar.call_void("setIndeterminate", "(Z)V", &[JValue::Bool(false)]);
                    bar.call_void("setMax", "(I)V", &[JValue::Int(100)]);
                    bar
                },
                Into::into,
                |_, _| {},
                Default::default(),
                &VIEW_REGISTRY_KEY,
            )
            .bind(PROP_PROGRESS, value),
        )
    }

    fn new_spinner() -> Self {
        Self::Spinner(NativeView::from_parts(
            |ctx| ProgressBarView(super::new_view(ctx, "android/widget/ProgressBar")),
            Into::into,
            |_, _| {},
            Default::default(),
            &VIEW_REGISTRY_KEY,
        ))
    }

    fn color(self, color: impl Signal<Value = Color> + 'static) -> Self {
        match self {
            Self::Bar(view) => Self::Bar(view.bind_keyed("color", move |view, ctx| {
                let scheme = ctx.use_context(&COLOR_SCHEME);
                PROP_BAR_COLOR.bind(ctx, view, move || {
                    let _ = scheme.as_ref().map(Signal::read);
                    color.read()
                });
            })),
            Self::Spinner(view) => Self::Spinner(view.bind_keyed("color", move |view, ctx| {
                let scheme = ctx.use_context(&COLOR_SCHEME);
                PROP_SPINNER_COLOR.bind(ctx, view, move || {
                    let _ = scheme.as_ref().map(Signal::read);
                    color.read()
                });
            })),
        }
    }
}

impl WithModifier for ProgressIndicator {
    fn modifier(self, modifier: Modifier) -> Self {
        match self {
            Self::Bar(bar) => Self::Bar(bar.modifier(modifier)),
            Self::Spinner(spinner) => Self::Spinner(spinner.modifier(modifier)),
        }
    }
}

impl Component for ProgressIndicator {
    fn setup(self: Box<Self>, ctx: &mut SetupContext) {
        match *self {
            Self::Bar(view) | Self::Spinner(view) => {
                view.setup_in_component(ctx);
            }
        }
    }
}
