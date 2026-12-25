use crate::Prop;
use crate::widgets::{self, Color, Modifier, NativeView, WithModifier};
use glib::object::Cast;
use kale_core::{Component, SetupContext, Signal, SignalExt};

pub enum ProgressIndicator {
    Bar(NativeView<gtk4::Widget, gtk4::ProgressBar>),
    Spinner(NativeView<gtk4::Widget, gtk4::Spinner>),
}

static PROP_FRACTION: Prop<ProgressIndicator, gtk4::ProgressBar, f64> =
    Prop::new(|widget, fraction| {
        widget.set_fraction(fraction);
    });

fn new_bar_widget(value: impl Signal<Value = f64> + 'static) -> ProgressIndicator {
    ProgressIndicator::Bar(
        NativeView::from_parts(
            |_| gtk4::ProgressBar::new(),
            |w| w.upcast(),
            |_, _| {},
            Default::default(),
            &super::VIEW_REGISTRY_KEY,
        )
        .bind(PROP_FRACTION, value),
    )
}

fn new_spinner_widget() -> ProgressIndicator {
    ProgressIndicator::Spinner(NativeView::from_parts(
        |_| {
            let spinner = gtk4::Spinner::new();
            spinner.start();
            spinner
        },
        |w| w.upcast(),
        |_, _| {},
        Default::default(),
        &super::VIEW_REGISTRY_KEY,
    ))
}

impl Component for ProgressIndicator {
    fn setup(self: Box<Self>, ctx: &mut SetupContext) {
        match *self {
            ProgressIndicator::Bar(bar) => {
                bar.setup_in_component(ctx);
            }
            ProgressIndicator::Spinner(spinner) => {
                spinner.setup_in_component(ctx);
            }
        }
    }
}

impl WithModifier for ProgressIndicator {
    fn modifier(self, modifier: Modifier) -> Self {
        match self {
            ProgressIndicator::Bar(bar) => ProgressIndicator::Bar(bar.modifier(modifier)),
            ProgressIndicator::Spinner(spinner) => {
                ProgressIndicator::Spinner(spinner.modifier(modifier))
            }
        }
    }
}

impl widgets::ProgressIndicator for ProgressIndicator {
    fn new_bar(value: impl Signal<Value = usize> + 'static) -> Self {
        new_bar_widget(value.map_value(|v| v as f64 / 100.0))
    }

    fn new_spinner() -> Self {
        new_spinner_widget()
    }

    fn color(self, color: impl Signal<Value = Color> + 'static) -> Self {
        match self {
            ProgressIndicator::Bar(bar) => {
                ProgressIndicator::Bar(bar.bind_keyed("color", move |view, ctx| {
                    let (class, provider) = super::attach_scoped_css(ctx, &view, "progress");
                    ctx.create_effect(move |_, _| {
                        let fill = super::label::css_color(color.read());
                        provider.load_from_string(&format!(
                            "progressbar.{class} > trough > progress {{ background-image: none; background-color: {fill}; border-color: {fill}; }}"
                        ));
                    });
                }))
            }
            ProgressIndicator::Spinner(spinner) => {
                ProgressIndicator::Spinner(spinner.bind_keyed("color", move |view, ctx| {
                    let (class, provider) = super::attach_scoped_css(ctx, &view, "spinner");
                    ctx.create_effect(move |_, _| {
                        let fg = super::label::css_color(color.read());
                        provider.load_from_string(&format!("spinner.{class} {{ color: {fg}; }}"));
                    });
                }))
            }
        }
    }
}
