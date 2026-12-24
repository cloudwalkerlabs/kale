use super::image_view::VectorPaintable;
use crate::Prop;
use crate::widgets::{
    self, ButtonRole, COLOR_SCHEME, Color, ColorScheme, Modifier, NativeView, VectorAsset,
    WithModifier, button_icon_size, contrasting_foreground, shade_color, use_theme,
};
use glib::object::Cast;
#[allow(deprecated)]
use gtk4::prelude::StyleContextExt;
use gtk4::prelude::{BoxExt, ButtonExt, WidgetExt};
use kale_core::{Component, SetupContext, Signal};

const BUTTON_ICON_PX: f32 = 16.0;

pub struct Button {
    view: NativeView<gtk4::Widget, gtk4::Button>,
    title: Box<dyn Signal<Value = String>>,
    icon: Option<Box<dyn Signal<Value = VectorAsset>>>,
    role: ButtonRole,
    accent: Option<Box<dyn Signal<Value = Color>>>,
}

impl Button {
    pub fn bind<FrameworkType: 'static, ValueType: 'static>(
        mut self,
        prop: Prop<FrameworkType, gtk4::Button, ValueType>,
        value: impl Signal<Value = ValueType> + 'static,
    ) -> Self {
        self.view = self.view.bind(prop, value);
        self
    }
}

pub static PROP_LABEL: Prop<Button, gtk4::Button, String> =
    Prop::new(|btn, text| btn.set_label(&text));

pub static PROP_ENABLED: Prop<Button, gtk4::Button, bool> =
    Prop::new(|btn, enabled| btn.set_sensitive(enabled));

fn bind_primary_accent(
    button: &gtk4::Button,
    ctx: &mut SetupContext,
    color: impl Signal<Value = Color> + 'static,
) {
    let provider = gtk4::CssProvider::new();
    #[allow(deprecated)]
    let style = button.style_context();
    #[allow(deprecated)]
    style.add_provider(&provider, gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION);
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
        let active = shade_color(accent, -0.15)
            .map(super::label::css_color)
            .unwrap_or_else(|| bg.clone());
        provider.load_from_string(&format!(
            "button.suggested-action {{ background-image: none; background-color: {bg}; color: {fg}; }}\
             button.suggested-action:hover {{ background-color: {hover}; }}\
             button.suggested-action:active {{ background-color: {active}; }}\
             button.suggested-action:disabled {{ opacity: 0.45; }}"
        ));
    });
}

impl WithModifier for Button {
    fn modifier(mut self, modifier: Modifier) -> Self {
        self.view = self.view.modifier(modifier);
        self
    }
}

impl Component for Button {
    fn setup(self: Box<Self>, ctx: &mut SetupContext) {
        let Self {
            view,
            title,
            icon,
            role,
            accent,
        } = *self;
        let (view, icon) = match icon {
            Some(icon) => (view, Some((title, icon))),
            None => (view.bind_first(PROP_LABEL, title), None),
        };
        let button = view.setup_in_component(ctx);
        for class in ["suggested-action", "destructive-action", "flat"] {
            button.remove_css_class(class);
        }
        if let Some(class) = match role {
            ButtonRole::Primary => Some("suggested-action"),
            ButtonRole::Destructive => Some("destructive-action"),
            ButtonRole::Plain => Some("flat"),
            ButtonRole::Default => None,
        } {
            button.add_css_class(class);
        }
        if role == ButtonRole::Primary {
            if let Some(accent) = accent {
                bind_primary_accent(&button, ctx, accent);
            } else if let Some(theme) = use_theme(ctx) {
                bind_primary_accent(&button, ctx, move || theme.read().colors.accent);
            }
        }
        if let Some((title, icon)) = icon {
            let content_box = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
            content_box.set_halign(gtk4::Align::Center);
            content_box.set_valign(gtk4::Align::Center);

            // `VectorPaintable` implements `gtk4::SymbolicPaintable`, so `gtk4::Image`
            // tints it automatically with the button's live CSS foreground color across
            // normal, hover, pressed, disabled, suggested/destructive, and dark/light states.
            let paintable = VectorPaintable::new();
            let image = gtk4::Image::from_paintable(Some(&paintable));
            image.set_pixel_size(BUTTON_ICON_PX as i32);

            let label = gtk4::Label::new(None);
            content_box.append(&image);
            content_box.append(&label);
            button.set_child(Some(&content_box));

            let scheme_signal = ctx.use_context(&COLOR_SCHEME);
            let button_for_content = button.clone();
            ctx.create_effect(move |_, _| {
                let text = title.read();
                let asset = icon.read();
                let scheme = scheme_signal
                    .as_ref()
                    .map(Signal::read)
                    .unwrap_or(ColorScheme::Light);
                let (w, h) = button_icon_size(asset, BUTTON_ICON_PX);
                image.set_pixel_size(w.max(h).round() as i32);
                paintable.set_asset(asset, scheme);
                let has_title = !text.is_empty();
                label.set_text(&text);
                label.set_visible(has_title);
                if has_title {
                    button_for_content.remove_css_class("image-button");
                } else {
                    button_for_content.add_css_class("image-button");
                }
                button_for_content.queue_resize();
            });
        }
    }
}

impl widgets::Button for Button {
    fn new(title: impl Signal<Value = String> + 'static, on_click: impl Fn() + 'static) -> Self {
        Self {
            view: NativeView::from_parts(
                move |_| {
                    let button = gtk4::Button::new();
                    button.connect_clicked(move |_| on_click());
                    button
                },
                |b| b.upcast(),
                |_, _| {},
                Default::default(),
                &super::VIEW_REGISTRY_KEY,
            ),
            title: Box::new(title),
            icon: None,
            role: ButtonRole::Default,
            accent: None,
        }
    }

    fn icon(mut self, asset: impl Signal<Value = VectorAsset> + 'static) -> Self {
        self.icon = Some(Box::new(asset));
        self
    }

    fn role(mut self, role: ButtonRole) -> Self {
        self.role = role;
        self
    }

    fn accent(mut self, color: impl Signal<Value = Color> + 'static) -> Self {
        self.accent = Some(Box::new(color));
        self
    }

    fn enabled(mut self, value: impl Signal<Value = bool> + 'static) -> Self {
        self.view = self.view.bind(PROP_ENABLED, value);
        self
    }
}
