use crate::Prop;
use crate::widgets::{
    self, ButtonRole, COLOR_SCHEME, Color, ColorScheme, Modifier, NativeView, VectorAsset,
    WithModifier, button_icon_size, contrasting_foreground, shade_color, use_theme,
};
use kale_core::{Component, SetupContext, Signal};
use naui_winui3::Microsoft::UI::Xaml::Controls::{
    Button as XamlButton, Control, Image as XamlImage, Orientation, StackPanel, TextBlock,
};
use naui_winui3::Microsoft::UI::Xaml::Media::{Brush, Stretch};
use naui_winui3::Microsoft::UI::Xaml::{
    Application, ElementTheme, FrameworkElement, HorizontalAlignment, ResourceDictionary,
    RoutedEventArgs, RoutedEventHandler, Style, Thickness, VerticalAlignment, Visibility,
};
use std::cell::RefCell;
use std::rc::Rc;
use windows::Foundation::PropertyValue;
use windows_core::{IInspectable, Interface};

const BUTTON_ICON_PX: f32 = 16.0;

pub struct Button {
    view: NativeView<super::NativeViewHandle, XamlButton>,
    title: Box<dyn Signal<Value = String>>,
    icon: Option<Box<dyn Signal<Value = VectorAsset>>>,
    enabled: Option<Rc<dyn Signal<Value = bool>>>,
    role: ButtonRole,
    accent: Option<Rc<dyn Signal<Value = Color>>>,
}

impl Button {
    pub fn bind<FrameworkType: 'static, ValueType: 'static>(
        mut self,
        prop: Prop<FrameworkType, XamlButton, ValueType>,
        value: impl Signal<Value = ValueType> + 'static,
    ) -> Self {
        self.view = self.view.bind(prop, value);
        self
    }

    pub(super) fn into_native_view(self) -> NativeView<super::NativeViewHandle, XamlButton> {
        self.view
    }
}

pub static PROP_CONTENT: Prop<Button, XamlButton, String> = Prop::new(|button, title| {
    let content = TextBlock::new().expect("failed to create WinUI Button content");
    super::ignore_error(content.SetText(&super::hstring(title)));
    super::ignore_error(button.SetContent(&content));
    super::ignore_error(button.InvalidateMeasure());
});

pub static PROP_ENABLED: Prop<Button, XamlButton, bool> =
    Prop::new(|button, enabled| super::ignore_error(button.SetIsEnabled(enabled)));

thread_local! {
    static CLICK_HANDLERS: RefCell<Vec<Option<Box<dyn Fn()>>>> = const { RefCell::new(Vec::new()) };
}

fn insert_click_handler(handler: impl Fn() + 'static) -> usize {
    CLICK_HANDLERS.with(|handlers| {
        let mut handlers = handlers.borrow_mut();
        if let Some((index, slot)) = handlers
            .iter_mut()
            .enumerate()
            .find(|(_, slot)| slot.is_none())
        {
            *slot = Some(Box::new(handler));
            index
        } else {
            handlers.push(Some(Box::new(handler)));
            handlers.len() - 1
        }
    })
}

fn call_click_handler(id: usize) {
    CLICK_HANDLERS.with(|handlers| {
        if let Some(Some(handler)) = handlers.borrow().get(id) {
            handler();
        }
    });
}

fn remove_click_handler(id: usize) {
    CLICK_HANDLERS.with(|handlers| {
        if let Some(slot) = handlers.borrow_mut().get_mut(id) {
            slot.take();
        }
    });
}

pub(super) fn attach_click(ctx: &SetupContext, button: &XamlButton, handler: impl Fn() + 'static) {
    let id = insert_click_handler(handler);
    let token = button
        .Click(&RoutedEventHandler::new(move |_, _| {
            call_click_handler(id);
            Ok(())
        }))
        .ok();
    let button = button.clone();
    ctx.on_cleanup(move || {
        if let Some(token) = token {
            super::ignore_error(button.RemoveClick(token));
        }
        remove_click_handler(id);
    });
}

pub(super) fn set_resource_brush(resources: &ResourceDictionary, key: &str, brush: &Brush) {
    if let (Ok(key), Ok(value)) = (
        PropertyValue::CreateString(&super::hstring(key)),
        brush.cast::<IInspectable>(),
    ) {
        let _ = resources.Insert(&key, &value);
    }
}

pub(super) fn remove_resource_keys(resources: &ResourceDictionary, keys: &[&str]) {
    for name in keys {
        if let Ok(key) = PropertyValue::CreateString(&super::hstring(name)) {
            let _ = resources.Remove(&key);
        }
    }
}

/// Nudges `RequestedTheme` on a single `FrameworkElement` so live updates to
/// its per-control `Resources()` lightweight-styling brushes take effect
/// immediately without rebuilding the control.
pub(super) fn refresh_theme_resources(fe: &FrameworkElement) {
    let Ok(prev) = fe.RequestedTheme() else {
        return;
    };
    let flip = match fe.ActualTheme() {
        Ok(ElementTheme::Dark) => ElementTheme::Light,
        _ => ElementTheme::Dark,
    };
    super::ignore_error(fe.SetRequestedTheme(flip));
    super::ignore_error(fe.SetRequestedTheme(prev));
}

pub(super) fn apply_style(view: &XamlButton, name: &str) {
    if let Ok(style) = Application::Current()
        .and_then(|app| app.Resources())
        .and_then(|resources| {
            let key = PropertyValue::CreateString(&super::hstring(name))?;
            resources.Lookup(&key)
        })
        .and_then(|style| style.cast::<Style>())
    {
        super::ignore_error(view.SetStyle(&style));
    }
}

const ACCENT_RESOURCE_KEYS: [&str; 6] = [
    "AccentButtonBackground",
    "AccentButtonBackgroundPointerOver",
    "AccentButtonBackgroundPressed",
    "AccentButtonForeground",
    "AccentButtonForegroundPointerOver",
    "AccentButtonForegroundPressed",
];

fn clear_primary_accent(view: &XamlButton) {
    if let Ok(resources) = view.Resources() {
        for name in ACCENT_RESOURCE_KEYS {
            if let Ok(key) = PropertyValue::CreateString(&super::hstring(name)) {
                let _ = resources.Remove(&key);
            }
        }
    }
    if let Ok(prop) = Control::BackgroundProperty() {
        super::ignore_error(view.ClearValue(&prop));
    }
    if let Ok(prop) = Control::ForegroundProperty() {
        super::ignore_error(view.ClearValue(&prop));
    }
}

fn apply_primary_accent(view: &XamlButton, color: Color, had_override: bool) -> bool {
    if color == Color::Accent {
        if had_override {
            clear_primary_accent(view);
        }
        return false;
    }
    let Ok(bg) = super::label::color_brush(color) else {
        return had_override;
    };
    let hover = super::label::color_brush(shade_color(color, 0.10).unwrap_or(color))
        .unwrap_or_else(|_| bg.clone());
    let pressed = super::label::color_brush(shade_color(color, -0.14).unwrap_or(color))
        .unwrap_or_else(|_| bg.clone());
    let fg = super::label::color_brush(contrasting_foreground(color));

    if let Ok(resources) = view.Resources() {
        set_resource_brush(&resources, "AccentButtonBackground", &bg);
        set_resource_brush(&resources, "AccentButtonBackgroundPointerOver", &hover);
        set_resource_brush(&resources, "AccentButtonBackgroundPressed", &pressed);
        if let Ok(fg) = &fg {
            set_resource_brush(&resources, "AccentButtonForeground", fg);
            set_resource_brush(&resources, "AccentButtonForegroundPointerOver", fg);
            set_resource_brush(&resources, "AccentButtonForegroundPressed", fg);
        }
    }
    super::ignore_error(view.SetBackground(&bg));
    if let Ok(fg) = fg {
        super::ignore_error(view.SetForeground(&fg));
    }
    true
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
            enabled,
            role,
            accent,
        } = *self;
        let (view, icon) = match icon {
            Some(icon) => (view, Some((title, icon))),
            None => (view.bind_first(PROP_CONTENT, title), None),
        };
        let button = view.setup_in_component(ctx);
        let theme = use_theme(ctx);
        match role {
            ButtonRole::Primary => {
                apply_style(&button, "AccentButtonStyle");
                if let Some(accent) = accent.clone() {
                    let button = button.clone();
                    ctx.create_effect(move |_, had_override: Option<bool>| {
                        apply_primary_accent(&button, accent.read(), had_override.unwrap_or(false))
                    });
                } else if let Some(theme) = theme.clone() {
                    let button = button.clone();
                    ctx.create_effect(move |_, had_override: Option<bool>| {
                        apply_primary_accent(
                            &button,
                            theme.read().colors.accent,
                            had_override.unwrap_or(false),
                        )
                    });
                }
            }
            ButtonRole::Plain => apply_style(&button, "SubtleButtonStyle"),
            ButtonRole::Destructive => {
                if let Ok(brush) = super::label::color_brush(Color::Destructive) {
                    super::ignore_error(button.SetBackground(&brush));
                }
                if let Ok(fg) = super::label::color_brush(Color::OnAccent) {
                    super::ignore_error(button.SetForeground(&fg));
                }
            }
            ButtonRole::Default => {}
        }

        if let Some(enabled) = enabled.clone() {
            PROP_ENABLED.bind(ctx, button.clone(), enabled);
        }

        if let Some((title, icon)) = icon {
            let panel = StackPanel::new().expect("failed to create WinUI Button icon StackPanel");
            super::ignore_error(panel.SetOrientation(Orientation::Horizontal));
            super::ignore_error(panel.SetHorizontalAlignment(HorizontalAlignment::Center));
            super::ignore_error(panel.SetVerticalAlignment(VerticalAlignment::Center));

            let img = XamlImage::new().expect("failed to create WinUI Button icon Image");
            super::ignore_error(img.SetStretch(Stretch::Uniform));
            super::ignore_error(img.SetVerticalAlignment(VerticalAlignment::Center));

            let label = TextBlock::new().expect("failed to create WinUI Button label");
            super::ignore_error(label.SetVerticalAlignment(VerticalAlignment::Center));

            if let Ok(children) = panel.Children() {
                super::ignore_error(children.Append(&super::to_element(&img)));
                super::ignore_error(children.Append(&super::to_element(&label)));
            }
            super::ignore_error(button.SetContent(&panel));

            let color_scheme = ctx.use_context(&COLOR_SCHEME);
            let button_for_content = button.clone();
            ctx.create_effect(move |_, _| {
                let text = title.read();
                let asset = icon.read();
                let scheme = color_scheme
                    .as_ref()
                    .map(Signal::read)
                    .unwrap_or(ColorScheme::Light);
                let is_enabled = enabled.as_ref().is_none_or(|e| e.read());

                let (w, h) = button_icon_size(asset, BUTTON_ICON_PX);
                super::ignore_error(img.SetWidth(f64::from(w)));
                super::ignore_error(img.SetHeight(f64::from(h)));

                let tint = match role {
                    ButtonRole::Primary => {
                        let resolved = accent
                            .as_ref()
                            .map(|a| a.read())
                            .or_else(|| theme.as_ref().map(|t| t.read().colors.accent));
                        match resolved {
                            Some(color) if color != Color::Accent => contrasting_foreground(color),
                            _ => Color::OnAccent,
                        }
                    }
                    ButtonRole::Destructive => Color::OnAccent,
                    ButtonRole::Default | ButtonRole::Plain => Color::Label,
                };
                super::image::apply_vector_icon(&img, asset, Some(tint), scheme);
                if !is_enabled {
                    let current = img.Opacity().unwrap_or(1.0);
                    super::ignore_error(img.SetOpacity(current * 0.45));
                }

                let has_title = !text.is_empty();
                super::ignore_error(label.SetText(&super::hstring(&text)));
                super::ignore_error(label.SetVisibility(if has_title {
                    Visibility::Visible
                } else {
                    Visibility::Collapsed
                }));
                super::ignore_error(panel.SetSpacing(if has_title { 8.0 } else { 0.0 }));
                if has_title {
                    if let Ok(prop) = Control::PaddingProperty() {
                        super::ignore_error(button_for_content.ClearValue(&prop));
                    }
                } else {
                    super::ignore_error(button_for_content.SetPadding(Thickness {
                        Left: 8.0,
                        Top: 6.0,
                        Right: 8.0,
                        Bottom: 6.0,
                    }));
                }
                super::ignore_error(button_for_content.InvalidateMeasure());
            });
        }
    }
}

impl widgets::Button for Button {
    fn new(title: impl Signal<Value = String> + 'static, on_click: impl Fn() + 'static) -> Self {
        Self {
            view: NativeView::from_parts(
                move |ctx| {
                    let button = XamlButton::new().expect("failed to create WinUI Button");
                    let handler_id = insert_click_handler(on_click);
                    let handler = RoutedEventHandler::new(
                        move |_: windows_core::Ref<windows_core::IInspectable>,
                              _: windows_core::Ref<RoutedEventArgs>| {
                            call_click_handler(handler_id);
                            Ok(())
                        },
                    );
                    match button.Click(&handler) {
                        Ok(token) => {
                            let button_cleanup = button.clone();
                            ctx.on_cleanup(move || {
                                super::ignore_error(button_cleanup.RemoveClick(token));
                                remove_click_handler(handler_id);
                            });
                        }
                        Err(error) => {
                            tracing::warn!(?error, "failed to subscribe to WinUI Button Click");
                            ctx.on_cleanup(move || remove_click_handler(handler_id));
                        }
                    }
                    button
                },
                |button| super::to_element(&button),
                |_, _| {},
                Default::default(),
                &super::VIEW_REGISTRY_KEY,
            ),
            title: Box::new(title),
            icon: None,
            enabled: None,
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
        self.accent = Some(Rc::new(color));
        self
    }

    fn enabled(mut self, value: impl Signal<Value = bool> + 'static) -> Self {
        self.enabled = Some(Rc::new(value));
        self
    }
}
