use crate::Prop;
use crate::apple::action_target::ActionTarget;
use crate::widgets::{self, Color, NativeView, shade_color};
use block2::StackBlock;
use kale_core::Signal;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject};
use objc2::{
    ClassType, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel,
};
use objc2_app_kit::{
    NSAppearanceCustomization, NSColor, NSControlStateValueOff, NSControlStateValueOn, NSSwitch,
    NSUserInterfaceLayoutDirection, NSView,
};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use std::cell::{Cell, OnceCell};

pub type Toggle = NativeView<Retained<NSView>, Retained<NSSwitch>>;

#[derive(Default)]
struct SwitchState {
    accent: Cell<Option<Color>>,
    track: OnceCell<Retained<AnyObject>>,
    knob: OnceCell<Retained<AnyObject>>,
}

define_class!(
    #[unsafe(super(NSSwitch))]
    #[thread_kind = MainThreadOnly]
    #[name = "KaleSwitch"]
    #[ivars = SwitchState]
    struct KaleSwitch;

    impl KaleSwitch {
        #[unsafe(method(layout))]
        fn layout(&self) {
            unsafe { let _: () = msg_send![super(self), layout]; }
            self.update_layers();
        }

        #[unsafe(method(setState:))]
        fn set_state(&self, state: isize) {
            unsafe { let _: () = msg_send![super(self), setState: state]; }
            self.update_layers();
        }

        #[unsafe(method(setEnabled:))]
        fn set_enabled(&self, enabled: bool) {
            unsafe { let _: () = msg_send![super(self), setEnabled: enabled]; }
            self.update_layers();
        }

        #[unsafe(method(setHighlighted:))]
        fn set_highlighted(&self, highlighted: bool) {
            unsafe { let _: () = msg_send![super(self), setHighlighted: highlighted]; }
            self.update_layers();
        }

        #[unsafe(method(viewDidChangeEffectiveAppearance))]
        fn appearance_changed(&self) {
            unsafe { let _: () = msg_send![super(self), viewDidChangeEffectiveAppearance]; }
            self.update_layers();
        }
    }
);

impl KaleSwitch {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(SwitchState::default());
        unsafe { msg_send![super(this), init] }
    }

    fn set_accent(&self, color: Color) {
        let custom = (color != Color::Accent).then_some(color);
        self.ivars().accent.set(custom);
        self.update_layers();
    }

    fn ensure_layers(&self) -> Option<(&AnyObject, &AnyObject)> {
        self.setWantsLayer(true);
        let root_layer = self.layer()?;
        let layer_cls = AnyClass::get(c"CALayer")?;
        let track = self.ivars().track.get_or_init(|| unsafe {
            let layer: Retained<AnyObject> = msg_send![layer_cls, layer];
            let _: () = msg_send![&*root_layer, addSublayer: &*layer];
            layer
        });
        let knob = self.ivars().knob.get_or_init(|| unsafe {
            let layer: Retained<AnyObject> = msg_send![layer_cls, layer];
            let _: () = msg_send![&**track, addSublayer: &*layer];
            layer
        });
        Some((&**track, &**knob))
    }

    fn update_layers(&self) {
        let custom = self.ivars().accent.get();
        let subviews = self.subviews();
        let hide_native = custom.is_some();
        for subview in subviews.iter() {
            subview.setHidden(hide_native);
        }

        let Some(accent) = custom else {
            if let Some(track) = self.ivars().track.get() {
                unsafe {
                    let _: () = msg_send![&**track, setHidden: true];
                }
            }
            return;
        };

        let Some((track, knob)) = self.ensure_layers() else {
            return;
        };

        let bounds = self.bounds();
        let track_h = bounds.size.height.min(22.0).max(16.0);
        let track_w = bounds.size.width.min(38.0).max(track_h * 1.6);
        let track_x = bounds.origin.x + (bounds.size.width - track_w) * 0.5;
        let track_y = bounds.origin.y + (bounds.size.height - track_h) * 0.5;
        let track_frame = NSRect::new(
            NSPoint::new(track_x, track_y),
            NSSize::new(track_w, track_h),
        );

        let knob_d = (track_h - 4.0).max(10.0);
        let margin = (track_h - knob_d) * 0.5;
        let checked = self.state() == NSControlStateValueOn;
        let rtl =
            self.userInterfaceLayoutDirection() == NSUserInterfaceLayoutDirection::RightToLeft;
        let knob_on_right = checked != rtl;
        let knob_x = if knob_on_right {
            track_w - margin - knob_d
        } else {
            margin
        };
        let knob_frame = NSRect::new(NSPoint::new(knob_x, margin), NSSize::new(knob_d, knob_d));

        let highlighted = self.isHighlighted();
        let opacity: f32 = if self.isEnabled() { 1.0 } else { 0.45 };
        let appearance = self.effectiveAppearance();

        let tx_cls = AnyClass::get(c"CATransaction");
        if let Some(tx_cls) = tx_cls {
            unsafe {
                let _: () = msg_send![tx_cls, begin];
                let _: () = msg_send![tx_cls, setDisableActions: true];
            }
        }

        appearance.performAsCurrentDrawingAppearance(&StackBlock::new(|| {
            let track_color = if checked {
                let effective = if highlighted {
                    shade_color(accent, -0.14).unwrap_or(accent)
                } else {
                    accent
                };
                super::label::native_color(effective).CGColor()
            } else {
                NSColor::colorWithSRGBRed_green_blue_alpha(0.5, 0.5, 0.5, 0.28).CGColor()
            };
            let knob_color = NSColor::whiteColor().CGColor();
            let shadow_color = NSColor::blackColor().CGColor();
            unsafe {
                let _: () = msg_send![track, setHidden: false];
                let _: () = msg_send![track, setFrame: track_frame];
                let _: () = msg_send![track, setCornerRadius: track_h * 0.5];
                let _: () = msg_send![track, setBackgroundColor: &*track_color];
                let _: () = msg_send![track, setOpacity: opacity];

                let _: () = msg_send![knob, setFrame: knob_frame];
                let _: () = msg_send![knob, setCornerRadius: knob_d * 0.5];
                let _: () = msg_send![knob, setBackgroundColor: &*knob_color];
                let _: () = msg_send![knob, setShadowColor: &*shadow_color];
                let _: () = msg_send![knob, setShadowOpacity: 0.25f32];
                let _: () = msg_send![knob, setShadowRadius: 1.5f64];
                let _: () = msg_send![knob, setShadowOffset: NSSize::new(0.0, -0.5)];
            }
        }));

        if let Some(tx_cls) = tx_cls {
            unsafe {
                let _: () = msg_send![tx_cls, commit];
            }
        }
    }
}

static CHECKED: Prop<Toggle, Retained<NSSwitch>, bool> = Prop::new(|view, checked| {
    view.setState(if checked {
        NSControlStateValueOn
    } else {
        NSControlStateValueOff
    });
});
static ENABLED: Prop<Toggle, Retained<NSSwitch>, bool> =
    Prop::new(|view, enabled| view.setEnabled(enabled));
static ACCENT: Prop<Toggle, Retained<NSSwitch>, Color> = Prop::new(|view, color| {
    if let Some(switch) = view.downcast_ref::<KaleSwitch>() {
        switch.set_accent(color);
    }
});

impl widgets::Toggle for Toggle {
    fn new(
        checked: impl Signal<Value = bool> + 'static,
        on_change: impl Fn(bool) + 'static,
    ) -> Self {
        NativeView::from_parts(
            move |_| {
                let mtm = MainThreadMarker::new().expect("must be on main thread");
                let view: Retained<NSSwitch> = KaleSwitch::new(mtm).into_super();
                let target = ActionTarget::new(
                    move |sender| {
                        if let Some(toggle) = sender.downcast_ref::<NSSwitch>() {
                            if let Some(switch) = toggle.downcast_ref::<KaleSwitch>() {
                                switch.update_layers();
                            }
                            on_change(toggle.state() == NSControlStateValueOn);
                        }
                    },
                    mtm,
                );
                unsafe {
                    view.setTarget(Some(target.as_object()));
                    view.setAction(Some(sel!(performAction:)));
                }
                ActionTarget::attach_to(target, view.as_super().as_super());
                view
            },
            |view| view.into_super().into_super(),
            |_, _| {},
            Default::default(),
            &super::VIEW_REGISTRY_KEY,
        )
        .bind(CHECKED, checked)
        .bind_theme_default("accent", |view, ctx, theme| {
            ACCENT.bind(ctx, view, move || theme.read().colors.accent);
        })
    }

    fn enabled(self, enabled: impl Signal<Value = bool> + 'static) -> Self {
        self.bind(ENABLED, enabled)
    }

    fn accent(self, color: impl Signal<Value = Color> + 'static) -> Self {
        self.bind_keyed("accent", move |view, ctx| {
            ACCENT.bind(ctx, view, color);
        })
    }
}
