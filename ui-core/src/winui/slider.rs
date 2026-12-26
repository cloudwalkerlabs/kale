use crate::widgets::{self, Color, NativeView, shade_color};
use kale_core::{SetupContext, Signal};
use naui_winui3::Microsoft::UI::Xaml::Controls::Primitives::{
    RangeBase, RangeBaseValueChangedEventArgs, RangeBaseValueChangedEventHandler,
};
use naui_winui3::Microsoft::UI::Xaml::Controls::{Control, Slider as XamlSlider};
use naui_winui3::Microsoft::UI::Xaml::FrameworkElement;
use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::rc::Rc;
use windows_core::{IInspectable, Interface, Ref};

pub type Slider = NativeView<super::NativeViewHandle, XamlSlider>;

const SLIDER_ACCENT_KEYS: [&str; 6] = [
    "SliderTrackValueFill",
    "SliderTrackValueFillPointerOver",
    "SliderTrackValueFillPressed",
    "SliderThumbBackground",
    "SliderThumbBackgroundPointerOver",
    "SliderThumbBackgroundPressed",
];

fn apply_slider_accent(view: &XamlSlider, color: Color, had_override: bool) -> bool {
    if color == Color::Accent {
        if had_override {
            if let Ok(resources) = view.Resources() {
                super::button::remove_resource_keys(&resources, &SLIDER_ACCENT_KEYS);
            }
            if let Ok(prop) = Control::ForegroundProperty() {
                super::ignore_error(view.ClearValue(&prop));
            }
            if let Ok(fe) = view.cast::<FrameworkElement>() {
                super::button::refresh_theme_resources(&fe);
            }
        }
        return false;
    }
    let Ok(bg) = super::label::color_brush(color) else {
        return had_override;
    };
    let hover = super::label::color_brush(shade_color(color, 0.10).unwrap_or(color))
        .unwrap_or_else(|_| bg.clone());
    let pressed = super::label::color_brush(shade_color(color, -0.14).unwrap_or(color))
        .unwrap_or_else(|_| bg.clone());

    if let Ok(resources) = view.Resources() {
        super::button::set_resource_brush(&resources, "SliderTrackValueFill", &bg);
        super::button::set_resource_brush(&resources, "SliderTrackValueFillPointerOver", &hover);
        super::button::set_resource_brush(&resources, "SliderTrackValueFillPressed", &pressed);
        super::button::set_resource_brush(&resources, "SliderThumbBackground", &bg);
        super::button::set_resource_brush(&resources, "SliderThumbBackgroundPointerOver", &hover);
        super::button::set_resource_brush(&resources, "SliderThumbBackgroundPressed", &pressed);
    }
    super::ignore_error(view.SetForeground(&bg));
    if let Ok(fe) = view.cast::<FrameworkElement>() {
        super::button::refresh_theme_resources(&fe);
    }
    true
}

fn bind_slider_accent(
    view: XamlSlider,
    ctx: &SetupContext,
    color: impl Signal<Value = Color> + 'static,
) {
    ctx.create_effect(move |_, had_override: Option<bool>| {
        apply_slider_accent(&view, color.read(), had_override.unwrap_or(false))
    });
}

struct SliderCallback {
    suppress: Rc<Cell<bool>>,
    on_change: Box<dyn Fn(usize)>,
}

thread_local! {
    static SLIDER_HANDLERS: RefCell<Vec<Option<SliderCallback>>> = const { RefCell::new(Vec::new()) };
}

fn insert_slider_handler(suppress: Rc<Cell<bool>>, on_change: impl Fn(usize) + 'static) -> usize {
    SLIDER_HANDLERS.with(|handlers| {
        let mut handlers = handlers.borrow_mut();
        let entry = SliderCallback {
            suppress,
            on_change: Box::new(on_change),
        };
        if let Some((index, slot)) = handlers
            .iter_mut()
            .enumerate()
            .find(|(_, slot)| slot.is_none())
        {
            *slot = Some(entry);
            index
        } else {
            handlers.push(Some(entry));
            handlers.len() - 1
        }
    })
}

fn call_slider_handler(id: usize, new_value: f64) {
    SLIDER_HANDLERS.with(|handlers| {
        if let Some(Some(entry)) = handlers.borrow().get(id) {
            if !entry.suppress.get() {
                (entry.on_change)(new_value.round().max(0.0) as usize);
            }
        }
    });
}

fn remove_slider_handler(id: usize) {
    SLIDER_HANDLERS.with(|handlers| {
        if let Some(slot) = handlers.borrow_mut().get_mut(id) {
            slot.take();
        }
    });
}

impl widgets::Slider for Slider {
    fn new(
        value: impl Signal<Value = usize> + 'static,
        range: impl Signal<Value = Range<usize>> + 'static,
        on_change: impl Fn(usize) + 'static,
    ) -> Self {
        let suppress = Rc::new(Cell::new(false));
        let suppress_for_props = Rc::clone(&suppress);
        NativeView::from_parts(
            move |ctx| {
                let slider = XamlSlider::new().expect("failed to create WinUI Slider");
                let handler_id = insert_slider_handler(Rc::clone(&suppress), on_change);
                let handler = RangeBaseValueChangedEventHandler::new(
                    move |_: Ref<IInspectable>, args: Ref<RangeBaseValueChangedEventArgs>| {
                        if let Some(args) = args.as_ref()
                            && let Ok(val) = args.NewValue()
                        {
                            call_slider_handler(handler_id, val);
                        }
                        Ok(())
                    },
                );
                match slider.ValueChanged(&handler) {
                    Ok(token) => {
                        let slider_cleanup = slider.clone();
                        ctx.on_cleanup(move || {
                            super::ignore_error(slider_cleanup.RemoveValueChanged(token));
                            remove_slider_handler(handler_id);
                        });
                    }
                    Err(error) => {
                        tracing::warn!(?error, "failed to subscribe to WinUI Slider ValueChanged");
                        ctx.on_cleanup(move || remove_slider_handler(handler_id));
                    }
                }

                let range_base = slider
                    .cast::<RangeBase>()
                    .expect("Slider should cast to RangeBase");
                // Bind range before value so the initial value is not clamped
                // against the default 0..100 range.
                ctx.create_effect({
                    let range_base = range_base.clone();
                    let suppress = Rc::clone(&suppress_for_props);
                    move |_, _| {
                        let r = range.read();
                        let prev = suppress.replace(true);
                        super::ignore_error(range_base.SetMinimum(r.start as f64));
                        super::ignore_error(range_base.SetMaximum(r.end as f64));
                        suppress.set(prev);
                    }
                });
                ctx.create_effect({
                    let suppress = Rc::clone(&suppress_for_props);
                    move |_, _| {
                        let v = value.read() as f64;
                        let prev = suppress.replace(true);
                        if let (Ok(dp), Ok(val)) = (
                            RangeBase::ValueProperty(),
                            windows::Foundation::PropertyValue::CreateDouble(v),
                        ) {
                            super::ignore_error(range_base.SetValue(&dp, &val));
                        }
                        suppress.set(prev);
                    }
                });

                slider
            },
            |slider| super::to_element(&slider),
            |_, _| {},
            Default::default(),
            &super::VIEW_REGISTRY_KEY,
        )
        .bind_theme_default("accent", |view, ctx, theme| {
            bind_slider_accent(view, ctx, move || theme.read().colors.accent);
        })
    }

    fn accent(self, color: impl Signal<Value = Color> + 'static) -> Self {
        self.bind_keyed("accent", move |view, ctx| {
            bind_slider_accent(view, ctx, color);
        })
    }
}
