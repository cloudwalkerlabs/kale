use crate::Prop;
use crate::widgets;
use crate::widgets::rich_text_options::{ResolvedRichLabelStyle, RichLabelOptions};
use crate::widgets::{
    Color, FontFamily, FontWeight, LAYOUT_DIRECTION, LayoutDirection, Modifier, NativeView,
    RichLabel, RichText, TextAlignment, WithModifier,
};
use glib::object::{Cast, ObjectExt};
use gtk4::pango;
#[allow(deprecated)]
use gtk4::prelude::StyleContextExt;
use gtk4::prelude::WidgetExt;
use kale_core::{Component, SetupContext, Signal};

type LabelView = NativeView<gtk4::Widget, gtk4::Label>;

pub struct Label {
    view: LabelView,
    rich: Option<RichLabelOptions>,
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
                let provider = label_color_provider(&view);
                options.bind(ctx, None, move |content, style, same_text| {
                    if let Some(color) = style.color {
                        provider
                            .load_from_string(&format!("label {{ color: {}; }}", css_color(color)));
                    }
                    apply_rich_text(&view, &content, style, same_text);
                });
            });
        }
        self.view.setup_in_component(ctx);
    }
}

impl RichLabel for Label {
    fn rich(text: impl Signal<Value = RichText> + 'static) -> Self {
        Self {
            view: base_label(),
            rich: Some(RichLabelOptions::new(text)),
        }
    }
}

pub static PROP_TEXT: Prop<Label, gtk4::Label, String> =
    Prop::new(|label, text| label.set_text(&text));

pub static PROP_HALIGN: Prop<Label, gtk4::Label, gtk4::Align> =
    Prop::new(|label, value| label.set_halign(value));

pub static PROP_XALIGN: Prop<Label, gtk4::Label, f32> =
    Prop::new(|label, value| label.set_xalign(value));

pub static PROP_FONT_SIZE: Prop<Label, gtk4::Label, f64> = Prop::new(|label, size| {
    let attrs = label
        .attributes()
        .and_then(|attrs| attrs.copy())
        .unwrap_or_else(pango::AttrList::new);
    let size_pango = (size * pango::SCALE as f64) as i32;
    attrs.change(pango::AttrSize::new(size_pango));
    label.set_attributes(Some(&attrs));
});

static PROP_MAX_LINES: Prop<Label, gtk4::Label, Option<usize>> = Prop::new(|view, lines| {
    view.set_lines(lines.map_or(-1, |lines| lines.clamp(1, i32::MAX as usize) as i32));
    view.set_ellipsize(if lines.is_some() {
        pango::EllipsizeMode::End
    } else {
        pango::EllipsizeMode::None
    });
});

static PROP_WEIGHT: Prop<Label, gtk4::Label, FontWeight> = Prop::new(|view, weight| {
    let attrs = view
        .attributes()
        .and_then(|attrs| attrs.copy())
        .unwrap_or_else(pango::AttrList::new);
    attrs.change(pango::AttrInt::new_weight(pango_weight(weight)));
    view.set_attributes(Some(&attrs));
});

static PROP_FONT_FAMILY: Prop<Label, gtk4::Label, FontFamily> = Prop::new(|view, family| {
    let attrs = view
        .attributes()
        .and_then(|attrs| attrs.copy())
        .unwrap_or_else(pango::AttrList::new);
    match family {
        FontFamily::System => {
            let _ = attrs.filter(|attr| attr.type_() == pango::AttrType::Family);
        }
        FontFamily::Monospace => {
            attrs.change(pango::AttrString::new_family("monospace"));
        }
    }
    view.set_attributes(Some(&attrs));
});

static PROP_SELECTABLE: Prop<Label, gtk4::Label, bool> = Prop::new(|view, selectable| {
    view.set_selectable(selectable);
});

fn bind_label_color(
    view: gtk4::Label,
    ctx: &mut kale_core::SetupContext,
    color: impl Signal<Value = Color> + 'static,
) {
    let provider = label_color_provider(&view);
    ctx.create_effect(move |_, _| {
        let value = css_color(color.read());
        provider.load_from_string(&format!("label {{ color: {value}; }}"));
    });
}

fn label_color_provider(view: &gtk4::Label) -> gtk4::CssProvider {
    let provider = gtk4::CssProvider::new();
    #[allow(deprecated)]
    let style = view.style_context();
    #[allow(deprecated)]
    style.add_provider(&provider, gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION);
    provider
}

impl widgets::Label for Label {
    fn status(status: impl Signal<Value = crate::widgets::StatusText> + 'static) -> Self {
        use crate::widgets::accessibility::observe_status;

        let status: std::rc::Rc<dyn Signal<Value = crate::widgets::StatusText>> =
            std::rc::Rc::new(status);
        let text = status.clone();
        let mut label = Self::new(move || text.read().text);
        label.view = label.view.bind_setup(move |view, ctx| {
            observe_status(ctx, status, move |text| {
                if text.is_empty() {
                    return;
                }
                let view = view.downgrade();
                glib::idle_add_local_once(move || {
                    if let Some(view) = view.upgrade().filter(|view| view.is_mapped()) {
                        super::accessibility::announce(view.upcast_ref(), &text);
                    }
                });
            });
        });
        label
    }

    fn new(text: impl Signal<Value = String> + 'static) -> Self {
        let view = base_label()
            .bind(PROP_TEXT, text)
            .bind_theme_default("color", |view, ctx, theme| {
                bind_label_color(view, ctx, move || theme.read().colors.text_primary);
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
            bind_label_color(view, ctx, color);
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
            ctx.create_effect(move |_, _| {
                let (xalign, justify) = match alignment.read() {
                    TextAlignment::Leading => (0.0, gtk4::Justification::Left),
                    TextAlignment::Center => (0.5, gtk4::Justification::Center),
                    TextAlignment::Trailing => (1.0, gtk4::Justification::Right),
                };
                view.set_xalign(xalign);
                view.set_justify(justify);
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

fn base_label() -> LabelView {
    NativeView::from_parts(
        |_| {
            let label = gtk4::Label::new(None);
            label.set_wrap(true);
            label.set_xalign(0.0);
            label.set_yalign(0.0);
            label
        },
        |l| l.upcast(),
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
            view.set_direction(match dir {
                LayoutDirection::Ltr => gtk4::TextDirection::Ltr,
                LayoutDirection::Rtl => gtk4::TextDirection::Rtl,
            });
        });
    })
}

fn apply_rich_text(
    view: &gtk4::Label,
    content: &RichText,
    style: ResolvedRichLabelStyle,
    same_text: bool,
) {
    use widgets::HorizontalAlignment;

    let attrs = pango::AttrList::new();
    if let Some(size) = style.font_size {
        attrs.insert(pango::AttrSize::new((size * pango::SCALE as f64) as i32));
    }
    if let Some(weight) = style.font_weight {
        attrs.insert(pango::AttrInt::new_weight(pango_weight(weight)));
    }
    if style.font_family == Some(FontFamily::Monospace) {
        attrs.insert(pango::AttrString::new_family("monospace"));
    }
    let insert = |attr: pango::Attribute, range: &std::ops::Range<usize>| {
        let mut attr = attr;
        attr.set_start_index(range.start as u32);
        attr.set_end_index(range.end as u32);
        attrs.change(attr);
    };
    for run in content.runs() {
        let style = run.style;
        if let Some(weight) = style.weight {
            insert(
                pango::AttrInt::new_weight(pango_weight(weight)).into(),
                &run.range,
            );
        }
        if style.italic {
            insert(
                pango::AttrInt::new_style(pango::Style::Italic).into(),
                &run.range,
            );
        }
        if style.underline {
            insert(
                pango::AttrInt::new_underline(pango::Underline::Single).into(),
                &run.range,
            );
        }
        if let Some(color) = style.color {
            let [r, g, b, a] = foreground_channels(view, color);
            insert(pango::AttrColor::new_foreground(r, g, b).into(), &run.range);
            insert(pango::AttrInt::new_foreground_alpha(a).into(), &run.range);
        }
    }
    let rtl = view.direction() == gtk4::TextDirection::Rtl;
    // GtkLabel mirrors both x alignment and justification in RTL.
    let (align, justify) = match (style.alignment, rtl) {
        (HorizontalAlignment::Left, false) | (HorizontalAlignment::Right, true) => {
            (0.0, gtk4::Justification::Left)
        }
        (HorizontalAlignment::Center, _) => (0.5, gtk4::Justification::Center),
        (HorizontalAlignment::Right, false) | (HorizontalAlignment::Left, true) => {
            (1.0, gtk4::Justification::Right)
        }
    };
    view.set_xalign(align);
    view.set_justify(justify);
    PROP_MAX_LINES.call(view, style.max_lines);
    if !same_text {
        view.set_text(content.text());
    }
    view.set_attributes(Some(&attrs));
}

fn pango_weight(weight: FontWeight) -> pango::Weight {
    match weight {
        FontWeight::Regular => pango::Weight::Normal,
        FontWeight::Medium => pango::Weight::Medium,
        FontWeight::Semibold => pango::Weight::Semibold,
        FontWeight::Bold => pango::Weight::Bold,
    }
}

#[allow(deprecated)]
fn foreground_channels(view: &gtk4::Label, color: Color) -> [u16; 4] {
    if let Some(channels) = color.rgba8() {
        return channels.map(|channel| u16::from(channel) * 257);
    }
    let (name, alpha_multiplier) = match color {
        Color::SecondaryLabel => ("theme_fg_color", 0.65),
        Color::Background => ("theme_bg_color", 1.0),
        Color::SecondaryBackground => ("theme_base_color", 1.0),
        Color::Accent | Color::Selection => ("theme_selected_bg_color", 1.0),
        Color::OnAccent | Color::OnSelection => ("theme_selected_fg_color", 1.0),
        Color::Destructive => ("error_color", 1.0),
        Color::Separator => ("theme_fg_color", 0.25),
        Color::InverseSurface => ("theme_fg_color", 255.0),
        _ => ("theme_fg_color", 1.0),
    };
    let context = view.style_context();
    let rgba = context
        .lookup_color(name)
        .unwrap_or_else(|| context.color());
    [
        rgba.red(),
        rgba.green(),
        rgba.blue(),
        rgba.alpha() * alpha_multiplier,
    ]
    .map(|channel| (channel.clamp(0.0, 1.0) * u16::MAX as f32).round() as u16)
}

pub(super) fn css_color(color: Color) -> String {
    match color {
        Color::Label => "@theme_fg_color".to_string(),
        Color::SecondaryLabel => "alpha(@theme_fg_color, 0.65)".to_string(),
        Color::Background => "@theme_bg_color".to_string(),
        Color::SecondaryBackground => "@theme_base_color".to_string(),
        Color::Accent | Color::Selection => "@theme_selected_bg_color".to_string(),
        Color::OnAccent | Color::OnSelection => "@theme_selected_fg_color".to_string(),
        // GTK clamps the multiplied alpha to 1. Saturate any visible theme foreground.
        Color::InverseSurface => "alpha(@theme_fg_color, 255)".to_string(),
        Color::Destructive => "@error_color".to_string(),
        Color::Separator => "alpha(@theme_fg_color, 0.25)".to_string(),
        value @ Color::Rgba { .. } => {
            let [r, g, b, a] = value.rgba8().unwrap();
            format!("rgba({r}, {g}, {b}, {})", f32::from(a) / 255.0)
        }
    }
}
