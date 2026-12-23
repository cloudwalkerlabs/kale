use super::flex::invalidate_layout;
use crate::Prop;
use crate::widgets::Color;
use crate::widgets::rich_text_options::RichLabelOptions;
use crate::widgets::{
    FontFamily, FontWeight, HorizontalAlignment, LAYOUT_DIRECTION, LayoutDirection, Modifier,
    NativeView, RichLabel, RichText, TextAlignment, WithModifier,
};
use kale_core::{Component, SetupContext, Signal};
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSFont, NSTextAlignment, NSTextField, NSView};
use objc2_foundation::NSString;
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

    fn current_font(&self, field: &NSTextField) -> Retained<NSFont> {
        let size = self.size.get().unwrap_or_else(|| {
            field
                .font()
                .map_or_else(NSFont::systemFontSize, |font| font.pointSize())
        });
        rich_font(size, self.weight.get(), self.family.get())
    }
}

#[derive(Clone)]
pub struct NativeLabel {
    field: Retained<NSTextField>,
    font: Rc<FontState>,
}

impl NativeLabel {
    fn new(mtm: MainThreadMarker) -> Self {
        let field = NSTextField::wrappingLabelWithString(&NSString::new(), mtm);
        field.setSelectable(false);
        Self {
            field,
            font: Rc::new(FontState::new()),
        }
    }

    fn apply_font(&self) {
        let font = self.font.current_font(&self.field);
        self.field.setFont(Some(&font));
        invalidate_layout(&self.field);
    }
}

type LabelView = NativeView<Retained<NSView>, NativeLabel>;

pub struct Label {
    view: LabelView,
    rich: Option<RichLabelOptions>,
}

impl Label {
    fn base() -> LabelView {
        NativeView::from_parts(
            |_| {
                let mtm = MainThreadMarker::new().expect("must be on main thread");
                NativeLabel::new(mtm)
            },
            |n| n.field.into_super().into_super(),
            |_, _| {},
            Modifier::default(),
            &super::VIEW_REGISTRY_KEY,
        )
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
                let base_size = view
                    .field
                    .font()
                    .map_or_else(NSFont::systemFontSize, |font| font.pointSize());
                let base_color = view
                    .field
                    .textColor()
                    .unwrap_or_else(objc2_app_kit::NSColor::labelColor);
                options.bind(ctx, Some(base_size), move |content, style, same_text| {
                    apply_rich_text(&view.field, &content, style, &base_color, same_text);
                });
            });
        }
        self.view.setup_in_component(ctx);
    }
}

impl RichLabel for Label {
    fn rich(text: impl Signal<Value = RichText> + 'static) -> Self {
        Self {
            view: Self::base(),
            rich: Some(RichLabelOptions::new(text)),
        }
    }
}

pub static PROP_ALIGNMENT: Prop<Label, NativeLabel, NSTextAlignment> =
    Prop::new(|view, alignment| {
        view.field.setAlignment(alignment);
    });

pub static PROP_STRINGVALUE: Prop<Label, NativeLabel, String> = Prop::new(|view, text| {
    view.field.setStringValue(&NSString::from_str(&text));
    invalidate_layout(&view.field);
});

pub static PROP_FONT_SIZE: Prop<Label, NativeLabel, f64> = Prop::new(|view, size| {
    view.font.size.set(Some(size));
    view.apply_font();
});

static PROP_COLOR: Prop<Label, NativeLabel, Color> = Prop::new(|view, color| {
    view.field.setTextColor(Some(&native_color(color)));
});

static PROP_MAX_LINES: Prop<Label, NativeLabel, Option<usize>> = Prop::new(|view, lines| {
    use objc2_app_kit::NSLineBreakMode;
    view.field.setMaximumNumberOfLines(
        lines.map_or(0, |lines| lines.clamp(1, isize::MAX as usize) as isize),
    );
    view.field.setLineBreakMode(if lines.is_some() {
        NSLineBreakMode::ByTruncatingTail
    } else {
        NSLineBreakMode::ByWordWrapping
    });
    invalidate_layout(&view.field);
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
    if !selectable {
        view.field.abortEditing();
    }
    view.field.setSelectable(selectable);
});

impl crate::widgets::Label for Label {
    fn status(status: impl Signal<Value = crate::widgets::StatusText> + 'static) -> Self {
        use crate::apple::app_loop::after_native_callback;
        use crate::widgets::accessibility::observe_status;
        use objc2::MainThreadOnly;
        use objc2::runtime::AnyObject;
        use objc2_app_kit::{
            NSAccessibilityAnnouncementKey, NSAccessibilityAnnouncementRequestedNotification,
            NSAccessibilityPostNotificationWithUserInfo, NSAccessibilityPriorityKey,
            NSAccessibilityPriorityLevel,
        };
        use objc2_foundation::{NSDictionary, NSNumber};
        use std::cell::RefCell;
        use std::rc::Rc;

        let status: std::rc::Rc<dyn Signal<Value = crate::widgets::StatusText>> =
            std::rc::Rc::new(status);
        let text = status.clone();
        let mut label = Self::new(move || text.read().text);
        label.view = label.view.bind_setup(move |view, ctx| {
            let pending = Rc::new(RefCell::new(String::new()));
            let post = after_native_callback(view.field.mtm(), {
                let pending = pending.clone();
                move || {
                    let Some(window) = view.field.window() else {
                        return;
                    };
                    let text = NSString::from_str(&pending.borrow());
                    let priority = NSNumber::new_isize(NSAccessibilityPriorityLevel::Medium.0);
                    // The notification takes a string and a numeric priority.
                    unsafe {
                        let info = NSDictionary::<NSString, AnyObject>::from_slices(
                            &[NSAccessibilityAnnouncementKey, NSAccessibilityPriorityKey],
                            &[&text, &priority],
                        );
                        NSAccessibilityPostNotificationWithUserInfo(
                            &window,
                            NSAccessibilityAnnouncementRequestedNotification,
                            Some(&info),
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
        let view = Self::base()
            .bind(PROP_STRINGVALUE, text)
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
        Self { view, rich: None }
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
        self.view = self.view.bind_keyed("selectable", move |view, ctx| {
            PROP_SELECTABLE.bind_if_changed(ctx, view, selectable);
        });
        self
    }
}

fn apply_rich_text(
    view: &NSTextField,
    content: &RichText,
    style: crate::widgets::rich_text_options::ResolvedRichLabelStyle,
    base_color: &objc2_app_kit::NSColor,
    same_text: bool,
) {
    use objc2::AnyThread;
    use objc2_app_kit::{
        NSFontAttributeName, NSFontManager, NSFontTraitMask, NSForegroundColorAttributeName,
        NSLineBreakMode, NSMutableParagraphStyle, NSParagraphStyleAttributeName,
        NSUnderlineStyleAttributeName,
    };
    use objc2_foundation::{NSMutableAttributedString, NSNumber, NSRange};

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
    let size = style.font_size.unwrap_or_else(|| NSFont::systemFontSize());
    let family = style.font_family.unwrap_or_default();
    let base_font = rich_font(size, style.font_weight.unwrap_or_default(), family);
    let color = style.color.map(native_color);
    unsafe {
        attributed.addAttribute_value_range(NSFontAttributeName, &base_font, full);
        attributed.addAttribute_value_range(
            NSForegroundColorAttributeName,
            color.as_deref().unwrap_or(base_color),
            full,
        );
        attributed.addAttribute_value_range(NSParagraphStyleAttributeName, &paragraph, full);
        for (range, run) in crate::apple::rich_text::utf16_runs(content) {
            if run.weight.is_some() || run.italic {
                let mut font = run.weight.map_or_else(
                    || base_font.clone(),
                    |weight| rich_font(size, weight, family),
                );
                if run.italic {
                    font = NSFontManager::sharedFontManager(view.mtm())
                        .convertFont_toHaveTrait(&font, NSFontTraitMask::ItalicFontMask);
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

    view.setMaximumNumberOfLines(
        style
            .max_lines
            .map_or(0, |lines| lines.clamp(1, isize::MAX as usize) as isize),
    );
    let cell = view.cell();
    if let Some(cell) = &cell {
        cell.setTruncatesLastVisibleLine(style.max_lines.is_some());
    }
    if same_text
        && let Some(cell) = cell
        && let Some(editor) = view.currentEditor()
        && let Ok(editor) = editor.downcast::<objc2_app_kit::NSTextView>()
        // The field editor uses the native text storage supplied by AppKit.
        && let Some(storage) = unsafe { editor.textStorage() }
    {
        let selection = editor.selectedRange();
        // The NSControl setter ends the field editor session. Keep the cell
        // and the live editor in sync without replacing that session.
        cell.setAttributedStringValue(&attributed);
        storage.setAttributedString(&attributed);
        editor.setSelectedRange(selection);
    } else {
        view.setAttributedStringValue(&attributed);
    }
    invalidate_layout(view);
}

pub(super) fn rich_font(size: f64, weight: FontWeight, family: FontFamily) -> Retained<NSFont> {
    use objc2_app_kit::{
        NSFontWeightBold, NSFontWeightMedium, NSFontWeightRegular, NSFontWeightSemibold,
    };

    let native = unsafe {
        match weight {
            FontWeight::Regular => NSFontWeightRegular,
            FontWeight::Medium => NSFontWeightMedium,
            FontWeight::Semibold => NSFontWeightSemibold,
            FontWeight::Bold => NSFontWeightBold,
        }
    };
    match family {
        FontFamily::System => NSFont::systemFontOfSize_weight(size, native),
        FontFamily::Monospace => NSFont::monospacedSystemFontOfSize_weight(size, native),
    }
}

pub(super) fn native_color(color: Color) -> Retained<objc2_app_kit::NSColor> {
    use objc2_app_kit::NSColor;
    match color {
        Color::Label => NSColor::labelColor(),
        Color::SecondaryLabel => NSColor::secondaryLabelColor(),
        Color::Background => NSColor::windowBackgroundColor(),
        Color::SecondaryBackground => NSColor::controlBackgroundColor(),
        Color::Accent => NSColor::controlAccentColor(),
        Color::Selection => NSColor::selectedContentBackgroundColor(),
        Color::OnSelection => NSColor::alternateSelectedControlTextColor(),
        Color::OnAccent => on_accent_color(),
        Color::InverseSurface => NSColor::labelColor().colorWithAlphaComponent(1.0),
        Color::Destructive => NSColor::systemRedColor(),
        Color::Separator => NSColor::separatorColor(),
        Color::Rgba { r, g, b, a } => NSColor::colorWithSRGBRed_green_blue_alpha(
            r.clamp(0.0, 1.0).into(),
            g.clamp(0.0, 1.0).into(),
            b.clamp(0.0, 1.0).into(),
            a.clamp(0.0, 1.0).into(),
        ),
    }
}

fn on_accent_color() -> Retained<objc2_app_kit::NSColor> {
    use block2::{RcBlock, StackBlock};
    use objc2::{ClassType, msg_send};
    use objc2_app_kit::{NSAppearance, NSColor, NSColorSpace};
    use std::cell::Cell;
    use std::ptr::{NonNull, null_mut};

    let black = NSColor::blackColor();
    let white = NSColor::whiteColor();
    let provider = RcBlock::new(move |appearance: NonNull<NSAppearance>| {
        let use_black = Cell::new(false);
        let resolve = StackBlock::new(|| {
            let accent = NSColor::controlAccentColor();
            if let Some(accent) = accent.colorUsingColorSpace(&NSColorSpace::sRGBColorSpace()) {
                let (mut r, mut g, mut b) = (0.0, 0.0, 0.0);
                unsafe { accent.getRed_green_blue_alpha(&mut r, &mut g, &mut b, null_mut()) };
                use_black.set(crate::widgets::prefers_black_foreground(
                    r as f32, g as f32, b as f32,
                ));
            }
        });
        unsafe { appearance.as_ref() }.performAsCurrentDrawingAppearance(&resolve);
        NonNull::from(if use_black.get() { &*black } else { &*white })
    });

    // AppKit copies the provider, which retains both of its possible return colors.
    unsafe {
        msg_send![NSColor::class(), colorWithName: None::<&NSString>, dynamicProvider: &*provider]
    }
}
