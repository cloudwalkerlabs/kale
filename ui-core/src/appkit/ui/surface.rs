use super::label::native_color;
use crate::appkit::appearance::APPEARANCE;
use crate::widgets::surface::SurfaceSignal;
use block2::StackBlock;
use objc2::msg_send;
use objc2::rc::Retained;
use objc2_app_kit::{NSAppearanceCustomization, NSView};
use reactive_core::{SetupContext, Signal};

pub(super) fn bind(ctx: &SetupContext, view: Retained<NSView>, style: SurfaceSignal) {
    view.setWantsLayer(true);
    let appearance = ctx.use_context(&APPEARANCE);
    ctx.create_effect(move |_, _| {
        let appearance = appearance
            .read()
            .unwrap_or_else(|| view.effectiveAppearance());
        let style = style.read().normalized();
        view.setAlphaValue(style.opacity.into());
        let Some(layer) = view.layer() else { return };
        let radius = f64::from(style.corner_radius);
        let width = style.border.map_or(0.0, |(width, _)| f64::from(width));
        // Layer colors are resolved immediately, outside the view's drawing pass.
        appearance.performAsCurrentDrawingAppearance(&StackBlock::new(|| {
            let background = style.background.map(|color| native_color(color).CGColor());
            let border = style.border.map(|(_, color)| native_color(color).CGColor());
            unsafe {
                let _: () = msg_send![&*layer, setBackgroundColor: background.as_deref()];
                let _: () = msg_send![&*layer, setBorderColor: border.as_deref()];
                let _: () = msg_send![&*layer, setCornerRadius: radius];
                let _: () = msg_send![&*layer, setBorderWidth: width];
            }
        }));
    });
}
