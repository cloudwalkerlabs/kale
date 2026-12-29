use super::flex::invalidate_layout;
use crate::Prop;
use crate::apple::action_target::ActionTarget;
use crate::widgets::{
    self, ButtonRole, Color, LAYOUT_DIRECTION, LayoutDirection, Modifier, NativeView, VectorAsset,
    WithModifier, button_icon_size, use_theme,
};
use kale_core::{Component, SetupContext, Signal};
use objc2::rc::Retained;
use objc2::{ClassType, MainThreadMarker, msg_send, sel};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::NSString;
#[allow(deprecated)]
use objc2_ui_kit::{
    UIButton, UIButtonType, UIColor, UIControl, UIControlEvents, UIControlState, UIEdgeInsets,
    UIGraphicsBeginImageContextWithOptions, UIGraphicsEndImageContext,
    UIGraphicsGetImageFromCurrentImageContext, UIImage, UIImageRenderingMode, UIView,
};

const BUTTON_ICON_PT: f32 = 18.0;

pub struct Button {
    view: NativeView<Retained<UIView>, Retained<UIButton>>,
    title: Box<dyn Signal<Value = String>>,
    icon: Option<Box<dyn Signal<Value = VectorAsset>>>,
    role: ButtonRole,
    accent: Option<Box<dyn Signal<Value = Color>>>,
    enabled: Option<Box<dyn Signal<Value = bool>>>,
}

impl Button {
    pub fn bind<FrameworkType: 'static, ValueType: 'static>(
        mut self,
        prop: Prop<FrameworkType, Retained<UIButton>, ValueType>,
        value: impl Signal<Value = ValueType> + 'static,
    ) -> Self {
        self.view = self.view.bind(prop, value);
        self
    }
}

pub static PROP_TITLE: Prop<Button, Retained<UIButton>, String> = Prop::new(|view, title| {
    view.setTitle_forState(Some(&NSString::from_str(&title)), UIControlState::Normal);
    invalidate_layout(view);
});

pub static PROP_ENABLED: Prop<Button, Retained<UIButton>, bool> =
    Prop::new(|view, enabled| view.setEnabled(enabled));

#[allow(deprecated)]
fn scaled_template_icon(asset: VectorAsset) -> Option<Retained<UIImage>> {
    let name = NSString::from_str(asset.name);
    let image = UIImage::imageNamed(&name)?;
    let (w, h) = button_icon_size(asset, BUTTON_ICON_PT);
    let target = CGSize::new(w as f64, h as f64);
    let current = unsafe { image.size() };
    let resized = if (current.width - target.width).abs() < 0.5
        && (current.height - target.height).abs() < 0.5
    {
        image
    } else {
        UIGraphicsBeginImageContextWithOptions(target, false, 0.0);
        image.drawInRect(CGRect::new(CGPoint::new(0.0, 0.0), target));
        let rendered = UIGraphicsGetImageFromCurrentImageContext();
        UIGraphicsEndImageContext();
        rendered.unwrap_or(image)
    };
    Some(resized.imageWithRenderingMode(UIImageRenderingMode::AlwaysTemplate))
}

#[allow(deprecated)]
fn apply_icon_insets(button: &UIButton, has_title: bool, rtl: bool) {
    if has_title {
        let half_gap = 3.0;
        let (img_left, img_right, title_left, title_right) = if rtl {
            (half_gap, -half_gap, -half_gap, half_gap)
        } else {
            (-half_gap, half_gap, half_gap, -half_gap)
        };
        button.setContentEdgeInsets(UIEdgeInsets {
            top: 6.0,
            left: 12.0 + half_gap,
            bottom: 6.0,
            right: 12.0 + half_gap,
        });
        button.setImageEdgeInsets(UIEdgeInsets {
            top: 0.0,
            left: img_left,
            bottom: 0.0,
            right: img_right,
        });
        button.setTitleEdgeInsets(UIEdgeInsets {
            top: 0.0,
            left: title_left,
            bottom: 0.0,
            right: title_right,
        });
    } else {
        button.setContentEdgeInsets(UIEdgeInsets {
            top: 8.0,
            left: 8.0,
            bottom: 8.0,
            right: 8.0,
        });
        button.setImageEdgeInsets(UIEdgeInsets {
            top: 0.0,
            left: 0.0,
            bottom: 0.0,
            right: 0.0,
        });
        button.setTitleEdgeInsets(UIEdgeInsets {
            top: 0.0,
            left: 0.0,
            bottom: 0.0,
            right: 0.0,
        });
    }
}

fn apply_primary_accent(view: &UIButton, color: Color) {
    let bg = super::label::native_color(color);
    let fg = super::label::native_color(crate::widgets::contrasting_foreground(color));
    view.setBackgroundColor(Some(&bg));
    unsafe { view.setTintColor(Some(&fg)) };
    view.setTitleColor_forState(Some(&fg), UIControlState::Normal);
    view.setTitleColor_forState(
        Some(&fg.colorWithAlphaComponent(0.65)),
        UIControlState::Highlighted,
    );
    view.setTitleColor_forState(
        Some(&fg.colorWithAlphaComponent(0.55)),
        UIControlState::Disabled,
    );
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
            enabled,
        } = *self;
        let (view, icon) = match icon {
            Some(icon) => (view, Some((title, icon))),
            None => (view.bind_first(PROP_TITLE, title), None),
        };
        let button = view.setup_in_component(ctx);
        if let Some((title, icon)) = icon {
            let button_for_content = button.clone();
            let layout_dir = ctx.use_context(&LAYOUT_DIRECTION);
            ctx.create_effect(move |_, _| {
                let text = title.read();
                let asset = icon.read();
                let rtl = layout_dir
                    .as_ref()
                    .is_some_and(|dir| dir.read() == LayoutDirection::Rtl);
                let has_title = !text.is_empty();
                let ns_title = has_title.then(|| NSString::from_str(&text));
                button_for_content.setTitle_forState(ns_title.as_deref(), UIControlState::Normal);
                let img = scaled_template_icon(asset);
                button_for_content.setImage_forState(img.as_deref(), UIControlState::Normal);
                apply_icon_insets(&button_for_content, has_title, rtl);
                invalidate_layout(&button_for_content);
            });
        }
        let mut dims_on_disable = false;
        match role {
            ButtonRole::Primary => {
                dims_on_disable = true;
                if let Some(accent) = accent {
                    let button = button.clone();
                    ctx.create_effect(move |_, _| {
                        apply_primary_accent(&button, accent.read());
                    });
                } else if let Some(theme) = use_theme(ctx) {
                    let button = button.clone();
                    ctx.create_effect(move |_, _| {
                        apply_primary_accent(&button, theme.read().colors.accent);
                    });
                } else {
                    let color: Retained<UIColor> =
                        unsafe { msg_send![UIColor::class(), systemBlueColor] };
                    button.setBackgroundColor(Some(&color));
                    let foreground = UIColor::whiteColor();
                    unsafe { button.setTintColor(Some(&foreground)) };
                    button.setTitleColor_forState(Some(&foreground), UIControlState::Normal);
                }
            }
            ButtonRole::Destructive => {
                dims_on_disable = true;
                let color: Retained<UIColor> =
                    unsafe { msg_send![UIColor::class(), systemRedColor] };
                button.setBackgroundColor(Some(&color));
                let foreground = UIColor::whiteColor();
                unsafe { button.setTintColor(Some(&foreground)) };
                button.setTitleColor_forState(Some(&foreground), UIControlState::Normal);
            }
            ButtonRole::Default | ButtonRole::Plain => {
                button.setBackgroundColor(None);
                unsafe { button.setTintColor(None) };
                button.setTitleColor_forState(None, UIControlState::Normal);
            }
        }
        if let Some(enabled) = enabled {
            if dims_on_disable {
                let button = button.clone();
                ctx.create_effect(move |_, _| {
                    let is_enabled = enabled.read();
                    button.setEnabled(is_enabled);
                    button.setAlpha(if is_enabled { 1.0 } else { 0.45 });
                });
            } else {
                PROP_ENABLED.bind(ctx, button, enabled);
            }
        }
    }
}

/// Installs a primary-action target for this component's lifetime. Use this on
/// a new control in a [`native_view`](super::native_view) factory. UIKit
/// holds targets weakly, so the cleanup closure keeps it alive.
pub fn on_action(ctx: &SetupContext, control: &UIControl, action: impl Fn() + 'static) {
    let target = ActionTarget::new(move |_| action(), MainThreadMarker::from(control));
    // SAFETY: ActionTarget implements performAction: with the signature UIKit expects.
    unsafe {
        control.addTarget_action_forControlEvents(
            Some(target.as_object()),
            sel!(performAction:),
            UIControlEvents::PrimaryActionTriggered,
        );
    }
    let control = Retained::<UIControl>::from(control);
    ctx.on_cleanup(move || unsafe {
        control.removeTarget_action_forControlEvents(
            Some(target.as_object()),
            Some(sel!(performAction:)),
            UIControlEvents::PrimaryActionTriggered,
        );
    });
}

impl widgets::Button for Button {
    fn new(title: impl Signal<Value = String> + 'static, on_click: impl Fn() + 'static) -> Self {
        Self {
            view: crate::uikit::native_view(move |ctx| {
                let mtm = MainThreadMarker::new().expect("must be on main thread");
                let button = UIButton::buttonWithType(UIButtonType::System, mtm);
                on_action(ctx, &button, on_click);
                button
            }),
            title: Box::new(title),
            icon: None,
            role: ButtonRole::Default,
            accent: None,
            enabled: None,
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
        self.enabled = Some(Box::new(value));
        self
    }
}
