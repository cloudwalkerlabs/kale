use crate::Prop;
use crate::widgets;
use crate::widgets::FontWeight;
use crate::widgets::{Color, LAYOUT_DIRECTION, LayoutDirection, NativeView, TextAlignment};
use glib::object::{Cast, ObjectExt};
use gtk4::pango;
#[allow(deprecated)]
use gtk4::prelude::StyleContextExt;
use gtk4::prelude::WidgetExt;
use reactive_core::Signal;

pub type Label = NativeView<gtk4::Widget, gtk4::Label>;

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
    attrs.change(pango::AttrInt::new_weight(match weight {
        FontWeight::Regular => pango::Weight::Normal,
        FontWeight::Medium => pango::Weight::Medium,
        FontWeight::Semibold => pango::Weight::Semibold,
        FontWeight::Bold => pango::Weight::Bold,
    }));
    view.set_attributes(Some(&attrs));
});

static PROP_SELECTABLE: Prop<Label, gtk4::Label, bool> = Prop::new(|view, selectable| {
    view.set_selectable(selectable);
});

fn bind_label_color(
    view: gtk4::Label,
    ctx: &mut reactive_core::SetupContext,
    color: impl Signal<Value = Color> + 'static,
) {
    let provider = gtk4::CssProvider::new();
    #[allow(deprecated)]
    let style = view.style_context();
    #[allow(deprecated)]
    style.add_provider(&provider, gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION);
    ctx.create_effect(move |_, _| {
        let value = css_color(color.read());
        provider.load_from_string(&format!("label {{ color: {value}; }}"));
    });
}

impl widgets::Label for Label {
    fn status(status: impl Signal<Value = crate::widgets::StatusText> + 'static) -> Self {
        use crate::widgets::accessibility::observe_status;

        let status: std::rc::Rc<dyn Signal<Value = crate::widgets::StatusText>> =
            std::rc::Rc::new(status);
        let text = status.clone();
        Self::new(move || text.read().text).bind_setup(move |view, ctx| {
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
        })
    }

    fn new(text: impl Signal<Value = String> + 'static) -> Self {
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
    }

    fn color(self, color: impl Signal<Value = Color> + 'static) -> Self {
        self.bind_keyed("color", move |view, ctx| {
            bind_label_color(view, ctx, color);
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
            ctx.create_effect(move |_, _| {
                let (xalign, justify) = match alignment.read() {
                    TextAlignment::Leading => (0.0, gtk4::Justification::Left),
                    TextAlignment::Center => (0.5, gtk4::Justification::Center),
                    TextAlignment::Trailing => (1.0, gtk4::Justification::Right),
                };
                view.set_xalign(xalign);
                view.set_justify(justify);
            });
        })
    }

    fn selectable(self, selectable: impl Signal<Value = bool> + 'static) -> Self {
        self.bind_keyed("selectable", move |view, ctx| {
            PROP_SELECTABLE.bind_if_changed(ctx, view, selectable);
        })
    }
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
