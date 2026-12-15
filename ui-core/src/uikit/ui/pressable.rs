use super::flex::measure_view;
use crate::apple::action_target::ActionTarget;
use crate::widgets::pressable::available_space;
use crate::widgets::scroll_view::host_content;
use crate::widgets::{self, NativePressable, NativeView};
use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_foundation::NSSize;
use objc2_ui_kit::{
    UIAccessibilityTraitButton, UIAccessibilityTraitNotEnabled, UIAccessibilityTraitSelected,
    UIAccessibilityTraits, UIButton, UIControlEvents, UIView,
};
use reactive_core::{Component, SetupContext, Signal};
use std::cell::OnceCell;
use taffy::Size;

pub type Pressable = NativePressable<Retained<UIView>, Retained<PressableButton>>;

define_class!(
    #[unsafe(super(UIButton))]
    #[thread_kind = MainThreadOnly]
    #[ivars = OnceCell<Retained<UIView>>]
    #[name = "ReactivePressable"]
    pub struct PressableButton;

    impl PressableButton {
        // A custom UIButton initialized without a system button type can
        // return no traits, even when its native enabled/selected flags change.
        #[unsafe(method(accessibilityTraits))]
        fn accessibility_traits(&self) -> UIAccessibilityTraits {
            let mut traits: UIAccessibilityTraits = unsafe {
                msg_send![super(self), accessibilityTraits]
            };
            let (button, selected, disabled) = unsafe {
                (UIAccessibilityTraitButton, UIAccessibilityTraitSelected, UIAccessibilityTraitNotEnabled)
            };
            traits &= !(selected | disabled);
            if traits == 0 {
                traits = button;
            }
            if self.isSelected() {
                traits |= selected;
            }
            if !self.isEnabled() {
                traits |= disabled;
            }
            traits
        }

        #[unsafe(method(layoutSubviews))]
        fn layout(&self) {
            unsafe { let _: () = msg_send![super(self), layoutSubviews]; }
            if let Some(child) = self.ivars().get() {
                child.setFrame(self.bounds());
            }
        }

        #[unsafe(method(sizeThatFits:))]
        fn size_that_fits(&self, proposed: NSSize) -> NSSize {
            let size = self.ivars().get().map(|view| {
                measure_view(view, Size::NONE, available_space(proposed.width, proposed.height))
            }).unwrap_or(Size::ZERO);
            NSSize::new(size.width.into(), size.height.into())
        }

        #[unsafe(method(intrinsicContentSize))]
        fn intrinsic_content_size(&self) -> NSSize {
            self.sizeThatFits(NSSize::new(0.0, 0.0))
        }

        #[unsafe(method(setHighlighted:))]
        fn set_highlighted(&self, highlighted: bool) {
            unsafe { let _: () = msg_send![super(self), setHighlighted: highlighted]; }
            if let Some(child) = self.ivars().get() {
                child.setAlpha(if highlighted { 0.6 } else { 1.0 });
            }
        }
    }
);

impl widgets::Pressable for Pressable {
    fn new<C: Component + 'static>(
        content: impl FnOnce(&mut SetupContext) -> C + 'static,
        on_press: impl Fn() + 'static,
    ) -> Self {
        NativePressable::with_handler(on_press, |on_press| {
            NativeView::from_parts(
                move |ctx| {
                    let mtm = MainThreadMarker::new().expect("must be on main thread");
                    let button = PressableButton::alloc(mtm).set_ivars(OnceCell::new());
                    let button: Retained<PressableButton> =
                        unsafe { msg_send![super(button), init] };
                    let target = ActionTarget::new(move |_| on_press(), mtm);
                    unsafe {
                        button.addTarget_action_forControlEvents(
                            Some(target.as_object()),
                            sel!(performAction:),
                            UIControlEvents::PrimaryActionTriggered,
                        );
                    }
                    ActionTarget::attach_to(target, &button);
                    host_content::<super::platform::UIKit, C>(ctx, content, |child| {
                        child.setUserInteractionEnabled(false);
                        button.addSubview(&child);
                        let _ = button.ivars().set(child);
                    });
                    button
                },
                |view| view.into_super().into_super().into_super(),
                |_, _| {},
                Default::default(),
                &super::VIEW_REGISTRY_KEY,
            )
        })
    }

    fn enabled(self, enabled: impl Signal<Value = bool> + 'static) -> Self {
        self.bind_enabled(enabled, |button, enabled| button.setEnabled(enabled))
    }

    fn selected(self, selected: impl Signal<Value = bool> + 'static) -> Self {
        self.bind_state("selected", selected, |button, selected| {
            button.setSelected(selected)
        })
    }
}
