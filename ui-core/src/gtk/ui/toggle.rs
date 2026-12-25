use crate::Prop;
use crate::widgets::{self, Color, NativeView, contrasting_foreground, shade_color};
use gtk4::prelude::*;
use kale_core::{SetupContext, Signal};
use std::cell::Cell;
use std::rc::Rc;

pub type Toggle = NativeView<gtk4::Widget, gtk4::Switch>;

static ENABLED: Prop<Toggle, gtk4::Switch, bool> =
    Prop::new(|view, enabled| view.set_sensitive(enabled));

fn bind_toggle_accent(
    view: &gtk4::Switch,
    ctx: &SetupContext,
    color: impl Signal<Value = Color> + 'static,
) {
    let (class, provider) = super::attach_scoped_css(ctx, view, "toggle");
    ctx.create_effect(move |_, _| {
        let accent = color.read();
        if accent == Color::Accent {
            provider.load_from_string("");
            return;
        }
        let bg = super::label::css_color(accent);
        let fg = super::label::css_color(contrasting_foreground(accent));
        let hover = shade_color(accent, 0.12)
            .map(super::label::css_color)
            .unwrap_or_else(|| bg.clone());
        provider.load_from_string(&format!(
            "switch.{class}:checked {{ background-image: none; background-color: {bg}; border-color: {bg}; color: {fg}; }}\
             switch.{class}:checked > slider {{ border-color: {bg}; }}\
             switch.{class}:checked:hover {{ background-color: {hover}; border-color: {hover}; }}\
             switch.{class}:checked:disabled {{ opacity: 0.45; }}"
        ));
    });
}

impl widgets::Toggle for Toggle {
    fn new(
        checked: impl Signal<Value = bool> + 'static,
        on_change: impl Fn(bool) + 'static,
    ) -> Self {
        NativeView::from_parts(
            move |ctx| {
                let view = gtk4::Switch::new();
                let updating = Rc::new(Cell::new(false));
                let handler = view.connect_active_notify({
                    let updating = updating.clone();
                    move |view| {
                        if !updating.get() {
                            on_change(view.is_active());
                        }
                    }
                });
                let cleanup_view = view.clone();
                ctx.on_cleanup(move || cleanup_view.disconnect(handler));
                let current = view.clone();
                ctx.create_effect(move |_, _| {
                    let checked = checked.read();
                    let was_updating = updating.replace(true);
                    current.set_active(checked);
                    updating.set(was_updating);
                });
                view
            },
            |view| view.upcast(),
            |_, _| {},
            Default::default(),
            &super::VIEW_REGISTRY_KEY,
        )
        .bind_theme_default("accent", |view, ctx, theme| {
            bind_toggle_accent(&view, ctx, move || theme.read().colors.accent);
        })
    }

    fn enabled(self, enabled: impl Signal<Value = bool> + 'static) -> Self {
        self.bind(ENABLED, enabled)
    }

    fn accent(self, color: impl Signal<Value = Color> + 'static) -> Self {
        self.bind_keyed("accent", move |view, ctx| {
            bind_toggle_accent(&view, ctx, color);
        })
    }
}
