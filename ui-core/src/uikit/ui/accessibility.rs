use crate::widgets::{Accessibility, AccessibilityRole, NativeAccessibility};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_foundation::NSString;
use objc2_ui_kit::{
    NSObjectUIAccessibility, UIAccessibilityTraitButton, UIAccessibilityTraitHeader,
    UIAccessibilityTraitImage, UIAccessibilityTraitLink, UIAccessibilityTraitSearchField,
    UIAccessibilityTraitStaticText, UIAccessibilityTraitSummaryElement, UIView,
};
use reactive_core::{SetupContext, Signal};
use std::rc::Rc;

impl NativeAccessibility for Retained<UIView> {
    fn bind_accessibility(
        ctx: &SetupContext,
        view: Self,
        value: Rc<dyn Signal<Value = Accessibility>>,
    ) {
        let mtm = MainThreadMarker::new().expect("must run on the main thread");
        let default_traits = view.accessibilityTraits(mtm);
        ctx.create_effect(move |_, previous_role: Option<Option<AccessibilityRole>>| {
            let a11y = value.read();
            let label = a11y.label.as_deref().map(NSString::from_str);
            view.setAccessibilityLabel(label.as_deref(), mtm);
            let hint = a11y.hint.as_deref().map(NSString::from_str);
            view.setAccessibilityHint(hint.as_deref(), mtm);
            if previous_role.flatten() != a11y.role {
                let traits = unsafe {
                    match a11y.role {
                        Some(AccessibilityRole::Button) => UIAccessibilityTraitButton,
                        Some(AccessibilityRole::Header) => UIAccessibilityTraitHeader,
                        Some(AccessibilityRole::Image) => UIAccessibilityTraitImage,
                        Some(AccessibilityRole::Link) => UIAccessibilityTraitLink,
                        Some(AccessibilityRole::StaticText) => UIAccessibilityTraitStaticText,
                        Some(AccessibilityRole::SearchField) => UIAccessibilityTraitSearchField,
                        Some(AccessibilityRole::Summary) => UIAccessibilityTraitSummaryElement,
                        None => default_traits,
                    }
                };
                view.setAccessibilityTraits(traits, mtm);
            }
            view.setAccessibilityElementsHidden(a11y.hidden, mtm);
            if a11y.hidden {
                view.setIsAccessibilityElement(false, mtm);
            } else if a11y.label.is_some() || a11y.hint.is_some() || a11y.role.is_some() {
                view.setIsAccessibilityElement(true, mtm);
            }
            a11y.role
        });
    }
}
