// These callers compile against the facade without starting a UI loop.
// Constructing a component must defer all native work until setup.
#[cfg(not(all(target_os = "macos", feature = "gtk")))]
use kale::prelude::*;

#[cfg(all(target_os = "macos", not(feature = "gtk")))]
#[test]
fn appkit_button() {
    use kale::platform::appkit::{button, native_view};
    use objc2_app_kit::NSButton;
    use objc2_foundation::MainThreadMarker;

    let view = native_view(|_| NSButton::new(MainThreadMarker::new().unwrap()))
        .bind(button::PROP_TITLE, "AppKit".to_owned());
    let _ = Stack::new().child(view);
}

#[cfg(all(target_os = "macos", not(feature = "gtk")))]
#[test]
fn customize_appkit_button() {
    use objc2::rc::Retained;
    use objc2_app_kit::{NSButton, NSEventModifierFlags};
    use objc2_foundation::NSString;

    const KEY: kale::Prop<(), Retained<NSButton>, bool> = kale::Prop::new(|button, enabled| {
        button.setKeyEquivalentModifierMask(NSEventModifierFlags::Command);
        button.setKeyEquivalent(&NSString::from_str(if enabled { "a" } else { "" }));
    });
    const TAG: kale::Prop<(), Retained<NSButton>, isize> =
        kale::Prop::new(|button, tag| button.setTag(tag));

    // Building the customized button needs no AppKit main thread until setup.
    let button = Button::new("Archive", || {})
        .bind(KEY, true)
        .on_setup(|ctx, button| {
            TAG.bind(ctx, button.clone(), 42isize);
            ctx.on_cleanup(|| {});
        });
    let _ = Stack::new().child(button);
}

#[cfg(target_os = "ios")]
#[test]
fn uikit_button() {
    use kale::platform::uikit::{button, native_view};
    use objc2_foundation::MainThreadMarker;
    use objc2_ui_kit::{UIButton, UIButtonType};

    let view = native_view(|ctx| {
        let button =
            UIButton::buttonWithType(UIButtonType::System, MainThreadMarker::new().unwrap());
        button::on_action(ctx, &button, || {});
        button
    })
    .bind(button::PROP_TITLE, "UIKit".to_owned());
    let _ = Stack::new().child(view);
}

#[cfg(target_os = "android")]
#[test]
fn android_button() {
    use jni::objects::JValue;
    use kale::platform::android::{ACTIVITY, ButtonView, JavaObject, button, native_view};

    let view = native_view(|ctx| {
        let activity = ctx.use_context(&ACTIVITY).unwrap().read();
        ButtonView(JavaObject::construct(
            "android/widget/Button",
            "(Landroid/content/Context;)V",
            &[JValue::Object(activity.as_obj())],
        ))
    })
    .bind(button::PROP_TITLE, "Android".to_owned());
    let _ = Stack::new().child(view);
}

#[cfg(target_os = "android")]
#[test]
fn customize_android_button() {
    use jni::objects::JValue;
    use kale::platform::android::{ButtonView, JavaObject};

    const ALL_CAPS: kale::Prop<(), ButtonView, bool> = kale::Prop::new(|button, caps| {
        button.call_void("setAllCaps", "(Z)V", &[JValue::Bool(caps)]);
        button.call_void("requestLayout", "()V", &[]);
    });

    fn watch(button: Button, make_watcher: impl FnOnce() -> JavaObject + 'static) -> Button {
        button.on_setup(move |ctx, view| {
            ALL_CAPS.bind(ctx, view.clone(), true);
            let watcher = make_watcher();
            let signature = "(Landroid/text/TextWatcher;)V";
            view.call_void(
                "addTextChangedListener",
                signature,
                &[JValue::Object(watcher.as_obj())],
            );
            let view = view.clone();
            ctx.on_cleanup(move || {
                view.call_void(
                    "removeTextChangedListener",
                    signature,
                    &[JValue::Object(watcher.as_obj())],
                );
            });
        })
    }

    // The app supplies the TextWatcher. Building the button needs no JNI environment.
    let button = Button::new("Archive", || {}).bind(ALL_CAPS, true);
    let _ = watch(button, || panic!("watcher created before setup"));
}

#[cfg(target_os = "android")]
#[test]
fn android_back_handler_api() {
    use kale::platform::android::{register_back_handler, register_scoped_back_handler};

    // Compile-time facade check without starting an Android activity.
    let _activity_level = || register_back_handler(|| false);
    let _scoped = |ctx: &SetupContext| register_scoped_back_handler(ctx, || false);
}

#[test]
fn deprecated_platform_back_handler_compat() {
    // Compatibility path remains callable on every target until removal in 0.8.0.
    let _compat = || {
        #[allow(deprecated)]
        <kale::DefaultPlatform as kale::widgets::Platform>::register_back_handler(|| false);
    };
}

#[cfg(target_os = "linux")]
#[test]
fn gtk_button() {
    use kale::platform::gtk::{button, native_view};

    let view = native_view(|_| gtk4::Button::new()).bind(button::PROP_LABEL, "GTK".to_owned());
    let _ = Stack::new().child(view);
}

#[cfg(target_os = "windows")]
#[test]
fn winui_button() {
    use kale::platform::winui::native_view;
    use naui_winui3::Microsoft::UI::Xaml::Controls::Button as XamlButton;

    const ENABLED: kale::Prop<(), XamlButton, bool> =
        kale::Prop::new(|button, enabled| button.SetIsEnabled(enabled).unwrap());
    let view = native_view(|_| XamlButton::new().unwrap()).bind(ENABLED, true);
    let _ = Stack::new().child(view);
}
