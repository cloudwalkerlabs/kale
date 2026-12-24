use crate::Prop;
use crate::widgets::{
    self, Color, FontFamily, FontWeight, LAYOUT_DIRECTION, LayoutDirection, NativeView, RichLabel,
    RichText, RichTextStyle, TextAlignment,
};
use kale_core::Signal;
use naui_winui3::Microsoft::UI::Xaml::Controls::TextBlock;
use naui_winui3::Microsoft::UI::Xaml::{
    FlowDirection, TextAlignment as XamlTextAlignment, TextWrapping,
};

pub type Label = NativeView<super::NativeViewHandle, TextBlock>;

pub static PROP_TEXT: Prop<Label, TextBlock, String> = Prop::new(|label, text| {
    super::ignore_error(label.SetText(&super::hstring(text)));
    super::ignore_error(label.InvalidateMeasure());
});

pub static PROP_FONT_SIZE: Prop<Label, TextBlock, f64> = Prop::new(|label, size| {
    super::ignore_error(label.SetFontSize(size));
    super::ignore_error(label.InvalidateMeasure());
});

pub static PROP_ALIGNMENT: Prop<Label, TextBlock, XamlTextAlignment> =
    Prop::new(|label, alignment| {
        super::ignore_error(label.SetTextAlignment(alignment));
    });

static PROP_COLOR: Prop<Label, TextBlock, Color> = Prop::new(|view, color| {
    if let Ok(brush) = color_brush(color) {
        super::ignore_error(view.SetForeground(&brush));
    }
});

static PROP_MAX_LINES: Prop<Label, TextBlock, Option<usize>> = Prop::new(|view, lines| {
    use naui_winui3::Microsoft::UI::Xaml::TextTrimming;
    super::ignore_error(
        view.SetMaxLines(lines.map_or(0, |lines| lines.clamp(1, i32::MAX as usize) as i32)),
    );
    super::ignore_error(view.SetTextTrimming(if lines.is_some() {
        TextTrimming::CharacterEllipsis
    } else {
        TextTrimming::None
    }));
    super::ignore_error(view.InvalidateMeasure());
});

static PROP_WEIGHT: Prop<Label, TextBlock, FontWeight> = Prop::new(|view, weight| {
    super::ignore_error(view.SetFontWeight(windows::UI::Text::FontWeight {
        Weight: weight as u16,
    }));
    super::ignore_error(view.InvalidateMeasure());
});

pub(super) fn monospace_font_family() -> windows_core::Result<windows_core::IInspectable> {
    use naui_winui3::Microsoft::UI::Xaml::{Markup::XamlReader, ResourceDictionary};
    use std::cell::RefCell;
    use windows::Foundation::PropertyValue;
    use windows_core::Interface;

    thread_local! {
        static CACHED: RefCell<Option<windows_core::IInspectable>> = const { RefCell::new(None) };
    }

    if let Some(font) = CACHED.with(|slot| slot.borrow().clone()) {
        return Ok(font);
    }

    let xaml = r#"
        <ResourceDictionary xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation"
                            xmlns:x="http://schemas.microsoft.com/winfx/2006/xaml">
            <FontFamily x:Key="Mono">Cascadia Mono, Consolas, Courier New</FontFamily>
        </ResourceDictionary>
    "#;
    let dict: ResourceDictionary = XamlReader::Load(&super::hstring(xaml))?.cast()?;
    let key = PropertyValue::CreateString(&super::hstring("Mono"))?;
    let font = dict.Lookup(&key)?;
    CACHED.with(|slot| *slot.borrow_mut() = Some(font.clone()));
    Ok(font)
}

static PROP_FONT_FAMILY: Prop<Label, TextBlock, FontFamily> = Prop::new(|view, family| {
    if let Ok(prop) = TextBlock::FontFamilyProperty() {
        match family {
            FontFamily::System => super::ignore_error(view.ClearValue(&prop)),
            FontFamily::Monospace => {
                if let Ok(font) = monospace_font_family() {
                    super::ignore_error(view.SetValue(&prop, &font));
                }
            }
        }
    }
    super::ignore_error(view.InvalidateMeasure());
});

static PROP_SELECTABLE: Prop<Label, TextBlock, bool> = Prop::new(|view, selectable| {
    super::ignore_error(view.SetIsTextSelectionEnabled(selectable));
    super::ignore_error(view.InvalidateMeasure());
});

impl widgets::Label for Label {
    fn status(status: impl Signal<Value = crate::widgets::StatusText> + 'static) -> Self {
        use crate::widgets::accessibility::observe_status;
        use naui_winui3::Microsoft::UI::Xaml::RoutedEventHandler;
        use std::sync::{Arc, Mutex};

        let status: std::rc::Rc<dyn Signal<Value = crate::widgets::StatusText>> =
            std::rc::Rc::new(status);
        let text = status.clone();
        Self::new(move || text.read().text).bind_setup(move |view, ctx| {
            let pending = Arc::new(Mutex::new(None::<String>));
            let loaded = view.Loaded(&RoutedEventHandler::new({
                let pending = pending.clone();
                let view = view.clone();
                move |_, _| {
                    let text = pending.lock().expect("pending status").take();
                    if let Some(text) = text {
                        super::ignore_error(super::accessibility::announce(
                            &super::to_element(&view),
                            &text,
                        ));
                    }
                    Ok(())
                }
            }));
            if let Ok(token) = loaded {
                let view = view.clone();
                ctx.on_cleanup(move || super::ignore_error(view.RemoveLoaded(token)));
            }

            observe_status(ctx, status, move |text| {
                if view.IsLoaded().unwrap_or(false) {
                    if !text.is_empty() {
                        super::ignore_error(super::accessibility::announce(
                            &super::to_element(&view),
                            &text,
                        ));
                    }
                } else {
                    *pending.lock().expect("pending status") = (!text.is_empty()).then_some(text);
                }
            });
        })
    }

    fn new(text: impl Signal<Value = String> + 'static) -> Self {
        base_label().bind(PROP_TEXT, text)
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
            ctx.create_effect(move |_, _| {
                let mapped = match alignment.read() {
                    TextAlignment::Leading => XamlTextAlignment::Left,
                    TextAlignment::Center => XamlTextAlignment::Center,
                    TextAlignment::Trailing => XamlTextAlignment::Right,
                };
                PROP_ALIGNMENT.call(&view, mapped);
            });
        })
    }

    fn selectable(self, selectable: impl Signal<Value = bool> + 'static) -> Self {
        self.bind_keyed("selectable", move |view, ctx| {
            PROP_SELECTABLE.bind_if_changed(ctx, view, selectable);
        })
    }
}

fn base_label() -> Label {
    NativeView::from_parts(
        |_| {
            let label = TextBlock::new().expect("failed to create WinUI TextBlock");
            super::ignore_error(label.SetTextWrapping(TextWrapping::Wrap));
            label
        },
        |label| super::to_element(&label),
        |_, _| {},
        Default::default(),
        &super::VIEW_REGISTRY_KEY,
    )
    .bind_setup(|view, ctx| {
        let direction = ctx.use_context(&LAYOUT_DIRECTION);
        ctx.create_effect(move |_, _| {
            let dir = direction
                .as_ref()
                .map_or(LayoutDirection::Ltr, |dir| dir.read());
            let flow = match dir {
                LayoutDirection::Ltr => FlowDirection::LeftToRight,
                LayoutDirection::Rtl => FlowDirection::RightToLeft,
            };
            super::ignore_error(view.SetFlowDirection(flow));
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

impl RichLabel for Label {
    fn rich(text: impl Signal<Value = RichText> + 'static) -> Self {
        base_label().bind_setup(move |view, ctx| {
            let scheme = ctx.use_context(&widgets::COLOR_SCHEME);
            let mut previous: Option<(RichText, Option<widgets::ColorScheme>)> = None;
            ctx.create_effect(move |_, _| {
                let current = (text.read(), scheme.as_ref().map(Signal::read));
                if previous.as_ref() == Some(&current) {
                    return;
                }
                let prior_text = previous.as_ref().map(|(text, _)| text);
                previous = match apply_rich_text(&view, &current.0, prior_text) {
                    Ok(()) => Some(current),
                    Err(error) => {
                        super::ignore_error::<()>(Err(error));
                        None
                    }
                };
            });
        })
    }
}

fn apply_rich_text(
    label: &TextBlock,
    content: &RichText,
    previous: Option<&RichText>,
) -> windows_core::Result<()> {
    use naui_winui3::Microsoft::UI::Xaml::Documents::{Inline, Run};
    use windows_core::Interface;

    let inlines = label.Inlines()?;
    let text = content.text();
    // Reuse the inline objects when possible so WinUI can keep its text selection.
    if let Some(previous) = previous.filter(|previous| {
        previous.text() == text
            && previous
                .runs()
                .iter()
                .map(|run| &run.range)
                .eq(content.runs().iter().map(|run| &run.range))
    }) {
        let mut index = 0;
        let mut end = 0;
        for (old, run) in previous.runs().iter().zip(content.runs()) {
            if run.range.start > end {
                index += 1;
            }
            let inline = inlines.GetAt(index)?.cast::<Run>()?;
            apply_run_style(&inline, run.style, old.style)?;
            index += 1;
            end = run.range.end;
        }
        return label.InvalidateMeasure();
    }

    let mut projected = Vec::<Inline>::with_capacity(content.runs().len() * 2 + 1);
    let mut end = 0;
    for run in content.runs() {
        if run.range.start > end {
            projected.push(make_run(
                &text[end..run.range.start],
                RichTextStyle::default(),
            )?);
        }
        projected.push(make_run(&text[run.range.clone()], run.style)?);
        end = run.range.end;
    }
    if end < text.len() {
        projected.push(make_run(&text[end..], RichTextStyle::default())?);
    }
    inlines.Clear()?;
    for run in projected {
        inlines.Append(&run)?;
    }
    label.InvalidateMeasure()
}

fn make_run(
    text: &str,
    style: RichTextStyle,
) -> windows_core::Result<naui_winui3::Microsoft::UI::Xaml::Documents::Inline> {
    use naui_winui3::Microsoft::UI::Xaml::Documents::Run;
    use windows_core::Interface;

    let run = Run::new()?;
    run.SetText(&super::hstring(text))?;
    apply_run_style(&run, style, RichTextStyle::default())?;
    run.cast()
}

fn apply_run_style(
    run: &naui_winui3::Microsoft::UI::Xaml::Documents::Run,
    style: RichTextStyle,
    previous: RichTextStyle,
) -> windows_core::Result<()> {
    use naui_winui3::Microsoft::UI::Xaml::Documents::TextElement;
    use windows::UI::Text::{FontStyle, TextDecorations};

    if style.weight != previous.weight {
        if let Some(weight) = style.weight {
            run.SetFontWeight(windows::UI::Text::FontWeight {
                Weight: weight as u16,
            })?;
        } else {
            run.ClearValue(&TextElement::FontWeightProperty()?)?;
        }
    }
    if style.italic != previous.italic {
        if style.italic {
            run.SetFontStyle(FontStyle::Italic)?;
        } else {
            run.ClearValue(&TextElement::FontStyleProperty()?)?;
        }
    }
    if style.underline != previous.underline {
        if style.underline {
            run.SetTextDecorations(TextDecorations::Underline)?;
        } else {
            run.ClearValue(&TextElement::TextDecorationsProperty()?)?;
        }
    }
    // Resolve semantic colors again when the scheme changes.
    if let Some(color) = style.color {
        run.SetForeground(&color_brush(color)?)?;
    } else if previous.color.is_some() {
        run.ClearValue(&TextElement::ForegroundProperty()?)?;
    }
    Ok(())
}

pub(super) fn color_brush(
    color: Color,
) -> windows_core::Result<naui_winui3::Microsoft::UI::Xaml::Media::Brush> {
    use naui_winui3::Microsoft::UI::Xaml::{Application, Media::SolidColorBrush};
    use windows::Foundation::PropertyValue;
    use windows_core::Interface;
    if let Some([r, g, b, a]) = color.rgba8() {
        let brush = SolidColorBrush::new()?;
        brush.SetColor(windows::UI::Color {
            A: a,
            R: r,
            G: g,
            B: b,
        })?;
        return brush.cast();
    }
    if color == Color::InverseSurface {
        let foreground = color_brush(Color::Label)?
            .cast::<SolidColorBrush>()?
            .Color()?;
        let brush = SolidColorBrush::new()?;
        brush.SetColor(windows::UI::Color {
            A: 255,
            ..foreground
        })?;
        return brush.cast();
    }

    let key = match color {
        Color::Label => "TextFillColorPrimaryBrush",
        Color::SecondaryLabel => "TextFillColorSecondaryBrush",
        Color::Background => "ApplicationPageBackgroundThemeBrush",
        Color::SecondaryBackground => "CardBackgroundFillColorDefaultBrush",
        Color::Accent => "AccentFillColorDefaultBrush",
        Color::OnAccent => "TextOnAccentFillColorPrimaryBrush",
        Color::Selection => "SystemColorHighlightBrush",
        Color::OnSelection => "SystemColorHighlightTextBrush",
        Color::Destructive => "SystemFillColorCriticalBrush",
        Color::Separator => "DividerStrokeColorDefaultBrush",
        Color::InverseSurface | Color::Rgba { .. } => unreachable!("color handled above"),
    };
    let key = PropertyValue::CreateString(&super::hstring(key))?;
    let brush = Application::Current()?
        .Resources()?
        .Lookup(&key)
        .and_then(|value| value.cast());
    match (color, brush) {
        // Use the Fluent accent pair if a host omits the system highlight resources.
        (Color::Selection, Err(_)) => color_brush(Color::Accent),
        (Color::OnSelection, Err(_)) => color_brush(Color::OnAccent),
        (_, result) => result,
    }
}
