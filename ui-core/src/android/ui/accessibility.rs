use crate::android::bindings::KaleDialogs;
use crate::android::{JavaObject, java};
use crate::widgets::{Accessibility, AccessibilityRole, NativeAccessibility};
use jni::objects::JString;
use jni::refs::IntoAuto;
use kale_core::{SetupContext, Signal};
use std::rc::Rc;

impl NativeAccessibility for JavaObject {
    fn bind_accessibility(
        ctx: &SetupContext,
        view: Self,
        value: Rc<dyn Signal<Value = Accessibility>>,
    ) {
        ctx.create_effect(move |_, _| {
            let a11y = value.read();
            let role = match a11y.role {
                None => -1,
                Some(AccessibilityRole::Button) => 0,
                Some(AccessibilityRole::Header) => 1,
                Some(AccessibilityRole::Image) => 2,
                Some(AccessibilityRole::Link) => 3,
                Some(AccessibilityRole::StaticText) => 4,
                Some(AccessibilityRole::SearchField) => 5,
                Some(AccessibilityRole::Summary) => 6,
            };
            java::with_env_checked("KaleDialogs.applyAccessibility", |env| {
                let dialogs = java::app_binding::<KaleDialogs>(env)?;
                let j_label = a11y
                    .label
                    .as_deref()
                    .map(|s| env.new_string(s).map(IntoAuto::auto))
                    .transpose()?;
                let j_hint = a11y
                    .hint
                    .as_deref()
                    .map(|s| env.new_string(s).map(IntoAuto::auto))
                    .transpose()?;
                let null = JString::null();
                let label_ref = j_label.as_deref().unwrap_or(&null);
                let hint_ref = j_hint.as_deref().unwrap_or(&null);
                dialogs.applyAccessibility(
                    env,
                    view.as_obj(),
                    label_ref,
                    hint_ref,
                    role,
                    a11y.hidden,
                )
            });
        });
    }
}
