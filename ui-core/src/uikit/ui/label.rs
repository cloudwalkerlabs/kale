use super::flex::invalidate_layout;
use crate::Prop;
use crate::widgets::Color;
use crate::widgets::rich_text_options::{ResolvedRichLabelStyle, RichLabelOptions};
use crate::widgets::{
    FontFamily, FontWeight, HorizontalAlignment, LAYOUT_DIRECTION, LayoutDirection, Modifier,
    NativeView, RichLabel, RichText, TextAlignment, WithModifier,
};
use kale_core::{Component, SetupContext, Signal};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_foundation::{NSRange, NSString};
use objc2_ui_kit::{
    NSLineBreakMode, NSTextAlignment, UIColor, UIEdgeInsets, UIFont, UILabel, UITextView, UIView,
};
use std::cell::Cell;
use std::rc::Rc;

struct FontState {
    size: Cell<Option<f64>>,
    weight: Cell<FontWeight>,
    family: Cell<FontFamily>,
}

impl FontState {
    fn new() -> Self {
        Self {
            size: Cell::new(None),
            weight: Cell::new(FontWeight::Regular),
            family: Cell::new(FontFamily::System),
        }
    }

    fn current_font(&self) -> Retained<UIFont> {
        let size = self.size.get().unwrap_or_else(UIFont::systemFontSize);
        rich_font(size, self.weight.get(), self.family.get())
    }
}

#[derive(Clone)]
enum NativeLabelKind {
    Plain(Retained<UILabel>),
    Selectable(Retained<UITextView>),
}

#[derive(Clone)]
pub struct NativeLabel {
    kind: NativeLabelKind,
    font: Rc<FontState>,
}

impl NativeLabel {
    fn new_plain(mtm: MainThreadMarker) -> Self {
        let label = UILabel::new(mtm);
        // Wrap onto as many lines as the width given by the parent needs.
        label.setNumberOfLines(0);
        Self {
            kind: NativeLabelKind::Plain(label),
            font: Rc::new(FontState::new()),
        }
    }

    fn new_selectable(mtm: MainThreadMarker) -> Self {
        let view = UITextView::new(mtm);
        view.setEditable(false);
        view.setSelectable(false);
        view.setScrollEnabled(false);
        view.setBackgroundColor(Some(&UIColor::clearColor()));
        view.setTextContainerInset(UIEdgeInsets {
            top: 0.0,
            left: 0.0,
            bottom: 0.0,
            right: 0.0,
        });
        let container = view.textContainer();
        container.setLineFragmentPadding(0.0);
        container.setMaximumNumberOfLines(0);
        container.setLineBreakMode(NSLineBreakMode::ByWordWrapping);
        let font = Rc::new(FontState::new());
        view.setFont(Some(&font.current_font()));
        Self {
            kind: NativeLabelKind::Selectable(view),
            font,
        }
    }

    fn as_ui_view(&self) -> &UIView {
        match &self.kind {
            NativeLabelKind::Plain(view) => view,
            NativeLabelKind::Selectable(view) => view,
        }
    }

    fn into_ui_view(self) -> Retained<UIView> {
        match self.kind {
            NativeLabelKind::Plain(view) => view.into_super(),
            NativeLabelKind::Selectable(view) => view.into_super().into_super(),
        }
    }

    fn apply_font(&self) {
        let font = self.font.current_font();
        match &self.kind {
            NativeLabelKind::Plain(view) => unsafe { view.setFont(Some(&font)) },
            NativeLabelKind::Selectable(view) => view.setFont(Some(&font)),
        }
        invalidate_layout(self.as_ui_view());
    }
}

pub struct Label {
    view: NativeView<Retained<UIView>, NativeLabel>,
    use_text_view: Rc<Cell<bool>>,
    rich: Option<RichLabelOptions>,
}

impl Label {
    fn base(rich: Option<RichLabelOptions>) -> Self {
        let use_text_view = Rc::new(Cell::new(false));
        let create_text_view = use_text_view.clone();
        let view = NativeView::from_parts(
            move |_| {
                let mtm = MainThreadMarker::new().expect("must be on main thread");
                if create_text_view.get() {
                    NativeLabel::new_selectable(mtm)
                } else {
                    NativeLabel::new_plain(mtm)
                }
            },
            NativeLabel::into_ui_view,
            |_, _| {},
            Default::default(),
            &super::VIEW_REGISTRY_KEY,
        );
        Self {
            view,
            use_text_view,
            rich,
        }
    }
}

impl RichLabel for Label {
    fn rich(text: impl Signal<Value = RichText> + 'static) -> Self {
        Self::base(Some(RichLabelOptions::new(text)))
    }
}

impl WithModifier for Label {
    fn modifier(mut self, modifier: Modifier) -> Self {
        self.view = self.view.modifier(modifier);
        self
    }
}

impl Component for Label {
    fn setup(mut self: Box<Self>, ctx: &mut SetupContext) {
        if let Some(options) = self.rich.take() {
            self.view = self.view.bind_setup(move |view, ctx| {
                options.bind(ctx, None, move |content, style, same_text| {
                    apply_rich_text(&view, &content, style, same_text);
                });
            });
        }
        self.view.setup_in_component(ctx);
    }
}

pub static PROP_TEXT: Prop<Label, NativeLabel, String> = Prop::new(|view, text| {
    let text = NSString::from_str(&text);
    match &view.kind {
        NativeLabelKind::Plain(label) => label.setText(Some(&text)),
        NativeLabelKind::Selectable(tv) => {
            // UIKit resets `font` and `textColor` to defaults when assigning
            // `text` to a `UITextView` whose `isSelectable` is false.
            let was_selectable = tv.isSelectable();
            if !was_selectable {
                tv.setSelectable(true);
            }
            tv.setText(Some(&text));
            if !was_selectable {
                tv.setSelectable(false);
            }
        }
    }
    invalidate_layout(view.as_ui_view());
});

pub static PROP_FONT_SIZE: Prop<Label, NativeLabel, f64> = Prop::new(|view, size| {
    view.font.size.set(Some(size));
    view.apply_font();
});

pub static PROP_ALIGNMENT: Prop<Label, NativeLabel, NSTextAlignment> =
    Prop::new(|view, alignment| match &view.kind {
        NativeLabelKind::Plain(label) => label.setTextAlignment(alignment),
        NativeLabelKind::Selectable(tv) => tv.setTextAlignment(alignment),
    });

static PROP_COLOR: Prop<Label, NativeLabel, Color> = Prop::new(|view, color| {
    let color = native_color(color);
    match &view.kind {
        NativeLabelKind::Plain(label) => unsafe { label.setTextColor(Some(&color)) },
        NativeLabelKind::Selectable(tv) => tv.setTextColor(Some(&color)),
    }
});

static PROP_MAX_LINES: Prop<Label, NativeLabel, Option<usize>> = Prop::new(|view, lines| {
    let line_break = if lines.is_some() {
        NSLineBreakMode::ByTruncatingTail
    } else {
        NSLineBreakMode::ByWordWrapping
    };
    match &view.kind {
        NativeLabelKind::Plain(label) => {
            label.setNumberOfLines(
                lines.map_or(0, |lines| lines.clamp(1, isize::MAX as usize) as isize),
            );
            label.setLineBreakMode(line_break);
        }
        NativeLabelKind::Selectable(tv) => {
            let container = tv.textContainer();
            container.setMaximumNumberOfLines(lines.unwrap_or(0));
            container.setLineBreakMode(line_break);
        }
    }
    invalidate_layout(view.as_ui_view());
});

static PROP_WEIGHT: Prop<Label, NativeLabel, FontWeight> = Prop::new(|view, weight| {
    view.font.weight.set(weight);
    view.apply_font();
});

static PROP_FONT_FAMILY: Prop<Label, NativeLabel, FontFamily> = Prop::new(|view, family| {
    view.font.family.set(family);
    view.apply_font();
});

static PROP_SELECTABLE: Prop<Label, NativeLabel, bool> = Prop::new(|view, selectable| {
    if let NativeLabelKind::Selectable(tv) = &view.kind {
        if !selectable {
            #[allow(deprecated)] // `selectedRanges` needs iOS 26.
            tv.setSelectedRange(NSRange::new(0, 0));
            let _ = tv.resignFirstResponder();
        }
        tv.setSelectable(selectable);
    }
});

impl crate::widgets::Label for Label {
    // The queued speech attribute also works on the iOS 16 deployment target.
    #[allow(deprecated)]
    fn status(status: impl Signal<Value = crate::widgets::StatusText> + 'static) -> Self {
        use crate::apple::app_loop::after_native_callback;
        use crate::widgets::accessibility::observe_status;
        use objc2::runtime::AnyObject;
        use objc2::{AnyThread, MainThreadOnly};
        use objc2_foundation::{NSAttributedString, NSDictionary, NSNumber};
        use objc2_ui_kit::{
            UIAccessibilityAnnouncementNotification, UIAccessibilityPostNotification,
            UIAccessibilitySpeechAttributeQueueAnnouncement,
        };
        use std::cell::RefCell;

        let status: std::rc::Rc<dyn Signal<Value = crate::widgets::StatusText>> =
            std::rc::Rc::new(status);
        let text = status.clone();
        let mut label = Self::new(move || text.read().text);
        label.view = label.view.bind_setup(move |view, ctx| {
            let pending = Rc::new(RefCell::new(String::new()));
            let post = after_native_callback(view.as_ui_view().mtm(), {
                let pending = pending.clone();
                move || {
                    if view.as_ui_view().window().is_none() {
                        return;
                    }
                    let text = NSString::from_str(&pending.borrow());
                    let queue = NSNumber::new_bool(true);
                    // Queue polite status speech behind speech already in progress.
                    unsafe {
                        let attributes = NSDictionary::<NSString, AnyObject>::from_slices(
                            &[UIAccessibilitySpeechAttributeQueueAnnouncement],
                            &[&queue],
                        );
                        let announcement = NSAttributedString::initWithString_attributes(
                            NSAttributedString::alloc(),
                            &text,
                            Some(&attributes),
                        );
                        UIAccessibilityPostNotification(
                            UIAccessibilityAnnouncementNotification,
                            Some(&announcement),
                        );
                    }
                }
            });
            observe_status(ctx, status, move |text| {
                if text.is_empty() {
                    return;
                }
                *pending.borrow_mut() = text;
                post();
            });
        });
        label
    }

    fn new(text: impl Signal<Value = String> + 'static) -> Self {
        let mut label = Self::base(None);
        label.view = label
            .view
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
            .bind_theme_default("font_family", |view, ctx, theme| {
                PROP_FONT_FAMILY
                    .bind_if_changed(ctx, view, move || theme.read().typography.body.font_family);
            });
        label
    }

    fn color(mut self, color: impl Signal<Value = Color> + 'static) -> Self {
        if let Some(rich) = &mut self.rich {
            rich.color = Some(Box::new(color));
            return self;
        }
        self.view = self.view.bind_keyed("color", move |view, ctx| {
            PROP_COLOR.bind(ctx, view, color);
        });
        self
    }

    fn max_lines(mut self, lines: impl Signal<Value = Option<usize>> + 'static) -> Self {
        if let Some(rich) = &mut self.rich {
            rich.max_lines = Some(Box::new(lines));
            return self;
        }
        self.view = self.view.bind(PROP_MAX_LINES, lines);
        self
    }

    fn font_weight(mut self, weight: impl Signal<Value = FontWeight> + 'static) -> Self {
        if let Some(rich) = &mut self.rich {
            rich.font_weight = Some(Box::new(weight));
            return self;
        }
        self.view = self.view.bind_keyed("font_weight", move |view, ctx| {
            PROP_WEIGHT.bind_if_changed(ctx, view, weight);
        });
        self
    }

    fn font_size(mut self, size: impl Signal<Value = f64> + 'static) -> Self {
        if let Some(rich) = &mut self.rich {
            rich.font_size = Some(Box::new(size));
            return self;
        }
        self.view = self.view.bind_keyed("font_size", move |view, ctx| {
            PROP_FONT_SIZE.bind_if_changed(ctx, view, size);
        });
        self
    }

    fn font_family(mut self, family: impl Signal<Value = FontFamily> + 'static) -> Self {
        if let Some(rich) = &mut self.rich {
            rich.font_family = Some(Box::new(family));
            return self;
        }
        self.view = self.view.bind_keyed("font_family", move |view, ctx| {
            PROP_FONT_FAMILY.bind_if_changed(ctx, view, family);
        });
        self
    }

    fn alignment(mut self, alignment: impl Signal<Value = TextAlignment> + 'static) -> Self {
        if let Some(rich) = &mut self.rich {
            rich.alignment = Some(Box::new(alignment));
            return self;
        }
        self.view = self.view.bind_keyed("alignment", move |view, ctx| {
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
        });
        self
    }

    fn selectable(mut self, selectable: impl Signal<Value = bool> + 'static) -> Self {
        self.use_text_view.set(true);
        self.view = self.view.bind_keyed("selectable", move |view, ctx| {
            PROP_SELECTABLE.bind_if_changed(ctx, view, selectable);
        });
        self
    }
}

fn apply_rich_text(
    view: &NativeLabel,
    content: &RichText,
    style: ResolvedRichLabelStyle,
    same_text: bool,
) {
    use objc2::AnyThread;
    use objc2_foundation::{NSMutableAttributedString, NSNumber};
    use objc2_ui_kit::{
        NSFontAttributeName, NSForegroundColorAttributeName, NSMutableParagraphStyle,
        NSParagraphStyleAttributeName, NSUnderlineStyleAttributeName,
        UIFontDescriptorSymbolicTraits,
    };

    let string = NSString::from_str(content.text());
    let attributed =
        NSMutableAttributedString::initWithString(NSMutableAttributedString::alloc(), &string);
    let full = NSRange::new(0, string.length());
    let paragraph = NSMutableParagraphStyle::new();
    paragraph.setAlignment(match style.alignment {
        HorizontalAlignment::Left => NSTextAlignment::Left,
        HorizontalAlignment::Center => NSTextAlignment::Center,
        HorizontalAlignment::Right => NSTextAlignment::Right,
    });
    paragraph.setLineBreakMode(NSLineBreakMode::ByWordWrapping);

    let size = style.font_size.unwrap_or_else(|| UIFont::systemFontSize());
    let family = style.font_family.unwrap_or_default();
    let base = rich_font(size, style.font_weight.unwrap_or_default(), family);
    let color = style.color.map_or_else(UIColor::labelColor, native_color);
    unsafe {
        attributed.addAttribute_value_range(NSFontAttributeName, &base, full);
        attributed.addAttribute_value_range(NSForegroundColorAttributeName, &color, full);
        attributed.addAttribute_value_range(NSParagraphStyleAttributeName, &paragraph, full);
        for (range, run) in crate::apple::rich_text::utf16_runs(content) {
            if run.weight.is_some() || run.italic {
                let mut font = run
                    .weight
                    .map_or_else(|| base.clone(), |weight| rich_font(size, weight, family));
                if run.italic {
                    let descriptor = font.fontDescriptor();
                    let traits =
                        descriptor.symbolicTraits() | UIFontDescriptorSymbolicTraits::TraitItalic;
                    if let Some(italic) = descriptor.fontDescriptorWithSymbolicTraits(traits) {
                        font = UIFont::fontWithDescriptor_size(&italic, size);
                    }
                }
                attributed.addAttribute_value_range(NSFontAttributeName, &font, range);
            }
            if run.underline {
                attributed.addAttribute_value_range(
                    NSUnderlineStyleAttributeName,
                    &NSNumber::new_i32(1),
                    range,
                );
            }
            if let Some(color) = run.color {
                attributed.addAttribute_value_range(
                    NSForegroundColorAttributeName,
                    &native_color(color),
                    range,
                );
            }
        }
    }

    match &view.kind {
        NativeLabelKind::Plain(label) => label.setAttributedText(Some(&attributed)),
        NativeLabelKind::Selectable(tv) => {
            let selectable = tv.isSelectable();
            #[allow(deprecated)] // selectedRanges needs iOS 26.
            let selection = (same_text && selectable).then(|| tv.selectedRange());
            if !selectable {
                tv.setSelectable(true);
            }
            tv.setAttributedText(Some(&attributed));
            if !selectable {
                tv.setSelectable(false);
            }
            if let Some(range) = selection {
                #[allow(deprecated)]
                tv.setSelectedRange(range);
            }
        }
    }
    PROP_MAX_LINES.call(view, style.max_lines);
}

pub(super) fn rich_font(size: f64, weight: FontWeight, family: FontFamily) -> Retained<UIFont> {
    use objc2_ui_kit::{
        UIFontWeightBold, UIFontWeightMedium, UIFontWeightRegular, UIFontWeightSemibold,
    };

    let weight = unsafe {
        match weight {
            FontWeight::Regular => UIFontWeightRegular,
            FontWeight::Medium => UIFontWeightMedium,
            FontWeight::Semibold => UIFontWeightSemibold,
            FontWeight::Bold => UIFontWeightBold,
        }
    };
    match family {
        FontFamily::System => UIFont::systemFontOfSize_weight(size, weight),
        FontFamily::Monospace => UIFont::monospacedSystemFontOfSize_weight(size, weight),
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
