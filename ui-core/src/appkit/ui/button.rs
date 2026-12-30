use super::flex::invalidate_layout;
use crate::apple::action_target::ActionTarget;
use crate::widgets::{
    ButtonRole, COLOR_SCHEME, Color, ColorScheme, Modifier, NativeView, VectorAsset, WithModifier,
    button_icon_size, use_theme,
};
use crate::{Prop, apple_view_props, widgets};
use kale_core::{Component, SetupContext, Signal};
use objc2::rc::Retained;
use objc2::sel;
use objc2_app_kit::{NSButton, NSCellImagePosition, NSColor, NSControl, NSImageScaling, NSView};
use objc2_foundation::{MainThreadMarker, NSSize, NSString};

const BUTTON_ICON_PT: f32 = 14.0;

type Setup = Box<dyn FnOnce(&SetupContext, &Retained<NSButton>)>;

pub struct Button {
    setup: Vec<Setup>,
    view: NativeView<Retained<NSView>, Retained<NSButton>>,
    title: Box<dyn Signal<Value = String>>,
    icon: Option<Box<dyn Signal<Value = VectorAsset>>>,
    role: ButtonRole,
    accent: Option<Box<dyn Signal<Value = Color>>>,
}

impl Button {
    /// Binds a property on the live button. The initial setter runs before
    /// role and accent styling and before combined title and icon setup.
    /// Later widget updates can overwrite properties they also manage.
    pub fn bind<FrameworkType: 'static, ValueType: 'static>(
        mut self,
        prop: Prop<FrameworkType, Retained<NSButton>, ValueType>,
        value: impl Signal<Value = ValueType> + 'static,
    ) -> Self {
        self.view = self.view.bind(prop, value);
        self
    }

    /// Runs once per mount on the UI thread, after the initial bindings,
    /// content and styling. Callbacks run in registration order on the same
    /// button used by `bind`. Clone the handle for cleanup if needed and
    /// use [`SetupContext::on_cleanup`] to remove any listeners you install.
    pub fn on_setup(
        mut self,
        setup: impl FnOnce(&SetupContext, &Retained<NSButton>) + 'static,
    ) -> Self {
        self.setup.push(Box::new(setup));
        self
    }
}

apple_view_props! {
    Button on NSButton {
        pub enabled: bool;
        pub highlighted: bool;
    }
}

pub static PROP_TITLE: Prop<Button, Retained<NSButton>, String> = Prop::new(|view, title| {
    view.setTitle(&NSString::from_str(&title));
    invalidate_layout(view);
});

impl WithModifier for Button {
    fn modifier(mut self, modifier: Modifier) -> Self {
        self.view = self.view.modifier(modifier);
        self
    }
}

impl Component for Button {
    fn setup(self: Box<Self>, ctx: &mut SetupContext) {
        let Self {
            setup,
            view,
            title,
            icon,
            role,
            accent,
        } = *self;
        let (view, icon) = match icon {
            Some(icon) => (view, Some((title, icon))),
            None => (view.bind_first(PROP_TITLE, title), None),
        };
        let button = view.setup_in_component(ctx);
        button.setBordered(role != ButtonRole::Plain);
        if let Some((title, icon)) = icon {
            button.setImageHugsTitle(true);
            button.setImageScaling(NSImageScaling::ScaleProportionallyDown);
            let button_for_content = button.clone();
            let color_scheme = ctx.use_context(&COLOR_SCHEME);
            ctx.create_effect(move |_, _| {
                let text = title.read();
                let asset = icon.read();
                let scheme = color_scheme
                    .as_ref()
                    .map(Signal::read)
                    .unwrap_or(ColorScheme::Light);
                button_for_content.setTitle(&NSString::from_str(&text));
                if let Some(image) = super::image_view::load_vector_image(asset, scheme) {
                    let (w, h) = button_icon_size(asset, BUTTON_ICON_PT);
                    image.setSize(NSSize::new(w as f64, h as f64));
                    image.setTemplate(true);
                    button_for_content.setImage(Some(&image));
                    button_for_content.setImagePosition(if text.is_empty() {
                        NSCellImagePosition::ImageOnly
                    } else {
                        NSCellImagePosition::ImageLeading
                    });
                } else {
                    button_for_content.setImage(None);
                    button_for_content.setImagePosition(NSCellImagePosition::NoImage);
                }
                invalidate_layout(&button_for_content);
            });
        }
        match role {
            ButtonRole::Primary => {
                if let Some(accent) = accent {
                    let button = button.clone();
                    ctx.create_effect(move |_, _| {
                        let color = super::label::native_color(accent.read());
                        button.setBezelColor(Some(&color));
                    });
                } else if let Some(theme) = use_theme(ctx) {
                    let button = button.clone();
                    ctx.create_effect(move |_, _| {
                        let color = super::label::native_color(theme.read().colors.accent);
                        button.setBezelColor(Some(&color));
                    });
                } else {
                    button.setBezelColor(Some(&NSColor::controlAccentColor()));
                }
            }
            ButtonRole::Destructive => {
                button.setBezelColor(Some(&NSColor::systemRedColor()));
            }
            ButtonRole::Default | ButtonRole::Plain => {
                button.setBezelColor(None);
            }
        }
        for callback in setup {
            callback(ctx, &button);
        }
        invalidate_layout(&button);
    }
}

/// Installs a target and action for this component's lifetime. Use this on
/// a new control in a [`native_view`](super::native_view) factory. AppKit
/// holds the target weakly, so the cleanup closure keeps it alive.
pub fn on_action(ctx: &SetupContext, control: &NSControl, action: impl Fn() + 'static) {
    let target = ActionTarget::new(move |_| action(), MainThreadMarker::from(control));
    // SAFETY: ActionTarget implements performAction: with the signature AppKit expects.
    unsafe {
        control.setTarget(Some(target.as_object()));
        control.setAction(Some(sel!(performAction:)));
    }
    let control = Retained::<NSControl>::from(control);
    ctx.on_cleanup(move || {
        if control
            .target()
            .as_deref()
            .is_some_and(|current| std::ptr::eq(current, target.as_object()))
        {
            unsafe {
                control.setAction(None);
                control.setTarget(None);
            }
        }
    });
}

impl widgets::Button for Button {
    fn new(title: impl Signal<Value = String> + 'static, on_click: impl Fn() + 'static) -> Self {
        Self {
            setup: Vec::new(),
            view: crate::appkit::native_view(move |ctx| {
                let mtm = MainThreadMarker::new().expect("must be on main thread");
                let button = unsafe {
                    NSButton::buttonWithTitle_target_action(&NSString::new(), None, None, mtm)
                };
                on_action(ctx, &button, on_click);
                button
            }),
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
