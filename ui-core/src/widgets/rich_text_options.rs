use super::{
    COLOR_SCHEME, Color, ColorScheme, FontFamily, FontWeight, HorizontalAlignment,
    LAYOUT_DIRECTION, LayoutDirection, RichText, TextAlignment, use_theme,
};
use kale_core::{SetupContext, Signal};

pub(crate) struct RichLabelOptions {
    text: Box<dyn Signal<Value = RichText>>,
    pub color: Option<Box<dyn Signal<Value = Color>>>,
    pub max_lines: Option<Box<dyn Signal<Value = Option<usize>>>>,
    pub font_weight: Option<Box<dyn Signal<Value = FontWeight>>>,
    pub font_size: Option<Box<dyn Signal<Value = f64>>>,
    pub font_family: Option<Box<dyn Signal<Value = FontFamily>>>,
    pub alignment: Option<Box<dyn Signal<Value = TextAlignment>>>,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) struct ResolvedRichLabelStyle {
    pub color: Option<Color>,
    pub max_lines: Option<usize>,
    pub font_weight: Option<FontWeight>,
    pub font_size: Option<f64>,
    pub font_family: Option<FontFamily>,
    pub alignment: HorizontalAlignment,
    scheme: Option<ColorScheme>,
}

impl RichLabelOptions {
    pub fn new(text: impl Signal<Value = RichText> + 'static) -> Self {
        Self {
            text: Box::new(text),
            color: None,
            max_lines: None,
            font_weight: None,
            font_size: None,
            font_family: None,
            alignment: None,
        }
    }

    pub fn bind(
        self,
        ctx: &SetupContext,
        base_size: Option<f64>,
        mut apply: impl FnMut(RichText, ResolvedRichLabelStyle, bool) + 'static,
    ) {
        let theme = use_theme(ctx);
        let direction = ctx.use_context(&LAYOUT_DIRECTION);
        let scheme = ctx.use_context(&COLOR_SCHEME);
        ctx.create_effect(
            move |_, previous: Option<(RichText, ResolvedRichLabelStyle)>| {
                let theme = theme.as_ref().map(|theme| theme.read());
                let direction = direction
                    .as_ref()
                    .map_or(LayoutDirection::Ltr, Signal::read);
                let content = self.text.read();
                let style = ResolvedRichLabelStyle {
                    color: self
                        .color
                        .as_ref()
                        .map(Signal::read)
                        .or_else(|| theme.as_ref().map(|theme| theme.colors.text_primary)),
                    max_lines: self.max_lines.as_ref().and_then(Signal::read),
                    font_weight: self.font_weight.as_ref().map(Signal::read).or_else(|| {
                        theme
                            .as_ref()
                            .map(|theme| theme.typography.body.font_weight)
                    }),
                    font_size: self
                        .font_size
                        .as_ref()
                        .map(Signal::read)
                        .or_else(|| theme.as_ref().map(|theme| theme.typography.body.font_size))
                        .or(base_size),
                    font_family: self.font_family.as_ref().map(Signal::read).or_else(|| {
                        theme
                            .as_ref()
                            .map(|theme| theme.typography.body.font_family)
                    }),
                    scheme: scheme.as_ref().map(Signal::read),
                    alignment: self
                        .alignment
                        .as_ref()
                        .map_or(TextAlignment::Leading, Signal::read)
                        .resolve(direction),
                };
                if !previous
                    .as_ref()
                    .is_some_and(|(old, old_style)| old == &content && *old_style == style)
                {
                    let same_text = previous
                        .as_ref()
                        .is_some_and(|(old, _)| old.text() == content.text());
                    apply(content.clone(), style, same_text);
                }
                (content, style)
            },
        );
    }
}
