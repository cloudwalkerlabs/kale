use crate::widgets::{self, COLOR_SCHEME, Color, NativeView};
use kale_core::Signal;
use naui_winui3::Microsoft::UI::Xaml::Controls::Primitives::RangeBase;
use naui_winui3::Microsoft::UI::Xaml::Controls::{Control, ProgressBar, ProgressRing};
use windows_core::Interface;

pub type ProgressIndicator = NativeView<super::NativeViewHandle, super::NativeViewHandle>;

impl widgets::ProgressIndicator for ProgressIndicator {
    fn new_bar(value: impl Signal<Value = usize> + 'static) -> Self {
        NativeView::from_parts(
            move |ctx| {
                let bar = ProgressBar::new().expect("failed to create WinUI ProgressBar");
                super::ignore_error(bar.SetMinimum(0.0));
                super::ignore_error(bar.SetMaximum(100.0));
                super::ignore_error(bar.SetIsIndeterminate(false));

                ctx.create_effect({
                    let bar = bar.clone();
                    move |_, _| {
                        let v = value.read().min(100) as f64;
                        if let (Ok(dp), Ok(val)) = (
                            RangeBase::ValueProperty(),
                            windows::Foundation::PropertyValue::CreateDouble(v),
                        ) {
                            super::ignore_error(bar.SetValue(&dp, &val));
                        }
                    }
                });

                super::to_element(&bar)
            },
            |el| el,
            |_, _| {},
            Default::default(),
            &super::VIEW_REGISTRY_KEY,
        )
    }

    fn new_spinner() -> Self {
        NativeView::from_parts(
            |_| {
                let ring = ProgressRing::new().expect("failed to create WinUI ProgressRing");
                super::ignore_error(ring.SetIsActive(true));
                super::ignore_error(ring.SetIsIndeterminate(true));
                super::to_element(&ring)
            },
            |el| el,
            |_, _| {},
            Default::default(),
            &super::VIEW_REGISTRY_KEY,
        )
    }

    fn color(self, color: impl Signal<Value = Color> + 'static) -> Self {
        self.bind_keyed("color", move |view, ctx| {
            let scheme = ctx.use_context(&COLOR_SCHEME);
            ctx.create_effect(move |_, _| {
                let _ = scheme.as_ref().map(Signal::read);
                if let Ok(control) = view.cast::<Control>()
                    && let Ok(brush) = super::label::color_brush(color.read())
                {
                    super::ignore_error(control.SetForeground(&brush));
                }
            });
        })
    }
}
