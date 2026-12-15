use super::flex::invalidate_layout;
use crate::Prop;
use crate::widgets::Color;
use crate::widgets::FontWeight;
use crate::widgets::{
    HorizontalAlignment, LAYOUT_DIRECTION, LayoutDirection, NativeView, TextAlignment,
};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_foundation::NSString;
use objc2_ui_kit::{NSTextAlignment, UIFont, UILabel, UIView};
use reactive_core::Signal;

pub type Label = NativeView<Retained<UIView>, Retained<UILabel>>;

pub static PROP_TEXT: Prop<Label, Retained<UILabel>, String> = Prop::new(|view, text| {
    view.setText(Some(&NSString::from_str(&text)));
    invalidate_layout(view);
});

pub static PROP_FONT_SIZE: Prop<Label, Retained<UILabel>, f64> = Prop::new(|view, size| {
    let font = view.font().map_or_else(
        || UIFont::systemFontOfSize(size),
        |font| unsafe { UIFont::fontWithDescriptor_size(&font.fontDescriptor(), size) },
    );
    unsafe { view.setFont(Some(&font)) };
    invalidate_layout(view);
});

pub static PROP_ALIGNMENT: Prop<Label, Retained<UILabel>, NSTextAlignment> =
    Prop::new(|view, alignment| view.setTextAlignment(alignment));

static PROP_COLOR: Prop<Label, Retained<UILabel>, Color> = Prop::new(|view, color| unsafe {
    view.setTextColor(Some(&native_color(color)));
});

static PROP_MAX_LINES: Prop<Label, Retained<UILabel>, Option<usize>> = Prop::new(|view, lines| {
    use objc2_ui_kit::NSLineBreakMode;
    view.setNumberOfLines(lines.map_or(0, |lines| lines.clamp(1, isize::MAX as usize) as isize));
    view.setLineBreakMode(if lines.is_some() {
        NSLineBreakMode::ByTruncatingTail
    } else {
        NSLineBreakMode::ByWordWrapping
    });
    invalidate_layout(view);
});

static PROP_WEIGHT: Prop<Label, Retained<UILabel>, FontWeight> = Prop::new(|view, weight| {
    use objc2_ui_kit::{
        UIFontWeightBold, UIFontWeightMedium, UIFontWeightRegular, UIFontWeightSemibold,
    };
    let size = view
        .font()
        .map_or_else(UIFont::systemFontSize, |font| unsafe { font.pointSize() });
    let weight = unsafe {
        match weight {
            FontWeight::Regular => UIFontWeightRegular,
            FontWeight::Medium => UIFontWeightMedium,
            FontWeight::Semibold => UIFontWeightSemibold,
            FontWeight::Bold => UIFontWeightBold,
        }
    };
    unsafe { view.setFont(Some(&UIFont::systemFontOfSize_weight(size, weight))) };
    invalidate_layout(view);
});

impl crate::widgets::Label for Label {
    fn new(text: impl Signal<Value = String> + 'static) -> Self {
        NativeView::from_parts(
            |_| {
                let mtm = MainThreadMarker::new().expect("must be on main thread");
                let label = UILabel::new(mtm);
                // Wrap onto as many lines as the width given by the parent needs.
                label.setNumberOfLines(0);
                label
            },
            |label| label.into_super(),
            |_, _| {},
            Default::default(),
            &super::VIEW_REGISTRY_KEY,
        )
        .bind(PROP_TEXT, text)
        .bind_keyed("alignment", |view, ctx| {
            let direction = ctx.use_context(&LAYOUT_DIRECTION);
            PROP_ALIGNMENT.bind_if_changed(ctx, view, move || {
                let dir = direction
                    .as_ref()
                    .map_or(LayoutDirection::Ltr, |dir| dir.read());
                match TextAlignment::Leading.resolve(dir) {
                    HorizontalAlignment::Left => NSTextAlignment::Left,
                    HorizontalAlignment::Center => NSTextAlignment::Center,
                    HorizontalAlignment::Right => NSTextAlignment::Right,
                }
            });
        })
        .bind_theme_default("color", |view, ctx, theme| {
            PROP_COLOR.bind(ctx, view, move || theme.read().colors.text_primary);
        })
        .bind_theme_default("font_size", |view, ctx, theme| {
            PROP_FONT_SIZE
                .bind_if_changed(ctx, view, move || theme.read().typography.body.font_size);
        })
        .bind_theme_default("font_weight", |view, ctx, theme| {
            PROP_WEIGHT
                .bind_if_changed(ctx, view, move || theme.read().typography.body.font_weight);
        })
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

    fn alignment(self, alignment: impl Signal<Value = TextAlignment> + 'static) -> Self {
        self.bind_keyed("alignment", move |view, ctx| {
            let direction = ctx.use_context(&LAYOUT_DIRECTION);
            PROP_ALIGNMENT.bind_if_changed(ctx, view, move || {
                let dir = direction
                    .as_ref()
                    .map_or(LayoutDirection::Ltr, |dir| dir.read());
                match alignment.read().resolve(dir) {
                    HorizontalAlignment::Left => NSTextAlignment::Left,
                    HorizontalAlignment::Center => NSTextAlignment::Center,
                    HorizontalAlignment::Right => NSTextAlignment::Right,
                }
            });
        })
    }
}

pub(super) fn native_color(color: Color) -> Retained<objc2_ui_kit::UIColor> {
    use objc2::{ClassType, msg_send};
    use objc2_ui_kit::UIColor;
    unsafe {
        let class = UIColor::class();
        match color {
            Color::Label => msg_send![class, labelColor],
            Color::SecondaryLabel => msg_send![class, secondaryLabelColor],
            Color::Background => msg_send![class, systemBackgroundColor],
            Color::SecondaryBackground => msg_send![class, secondarySystemBackgroundColor],
            Color::Accent | Color::Selection => msg_send![class, systemBlueColor],
            Color::OnAccent | Color::OnSelection => on_accent_color(),
            Color::InverseSurface => UIColor::labelColor().colorWithAlphaComponent(1.0),
            Color::Destructive => msg_send![class, systemRedColor],
            Color::Separator => msg_send![class, separatorColor],
            Color::Rgba { r, g, b, a } => UIColor::colorWithRed_green_blue_alpha(
                r.clamp(0.0, 1.0).into(),
                g.clamp(0.0, 1.0).into(),
                b.clamp(0.0, 1.0).into(),
                a.clamp(0.0, 1.0).into(),
            ),
        }
    }
}

fn on_accent_color() -> Retained<objc2_ui_kit::UIColor> {
    use block2::RcBlock;
    use objc2_ui_kit::{UIColor, UITraitCollection};
    use std::ptr::{NonNull, null_mut};

    let black = UIColor::blackColor();
    let white = UIColor::whiteColor();
    let provider = RcBlock::new(move |traits: NonNull<UITraitCollection>| {
        let accent =
            UIColor::systemBlueColor().resolvedColorWithTraitCollection(unsafe { traits.as_ref() });
        let (mut r, mut g, mut b) = (0.0, 0.0, 0.0);
        let rgb = unsafe { accent.getRed_green_blue_alpha(&mut r, &mut g, &mut b, null_mut()) };
        let foreground =
            if rgb && crate::widgets::prefers_black_foreground(r as f32, g as f32, b as f32) {
                &black
            } else {
                &white
            };
        NonNull::from(&**foreground)
    });
    // UIKit copies the provider, which retains both of its possible return colors.
    unsafe { UIColor::colorWithDynamicProvider(&provider) }
}
