// These callers compile against the facade without starting a UI loop.
// Constructing a component must defer all native work until setup.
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

#[cfg(all(target_os = "macos", not(feature = "gtk")))]
#[test]
fn customize_appkit_text_input() {
    use objc2::rc::Retained;
    use objc2_app_kit::NSTextView;

    // Building the customized TextInput needs no AppKit main thread until setup.
    let _build = |ctx: &SetupContext| {
        let editor = TextEditor::new(ctx, "Draft");
        let input = TextInput::new(editor).on_setup(|ctx, text_view: &Retained<NSTextView>| {
            text_view.setPostsFrameChangedNotifications(true);
            ctx.on_cleanup(|| {});
        });
        Stack::new().child(input)
    };
}

#[cfg(all(target_os = "macos", not(feature = "gtk")))]
#[test]
fn appkit_subject_share_facade() {
    use kale::platform::appkit::{
        SubjectShareActivity, can_share_with_subject, share_with_subject,
    };

    let _check = || {
        let payload = ShareContent::text("Draft").with_url("https://kale.rs");
        let _ = can_share_with_subject(SubjectShareActivity::ComposeEmail, &payload);
        let _ = share_with_subject(SubjectShareActivity::ComposeEmail, "Subject", payload);
    };
}

#[cfg(all(target_os = "macos", not(feature = "gtk")))]
#[test]
fn appkit_host_child_facade() {
    use kale::platform::appkit::{host_child, pane};

    let _mount = |ctx: &SetupContext| {
        let child = host_child(ctx, Button::new("Child", || {}));
        let _: Option<objc2::rc::Retained<objc2_app_kit::NSView>> = child.view();
        let viewport = host_child(ctx, pane(Label::new("Pane")));
        let _: Option<objc2::rc::Retained<objc2_app_kit::NSView>> = viewport.view();
        (child, viewport)
    };
}

#[cfg(all(target_os = "macos", not(feature = "gtk")))]
#[test]
fn appkit_mount_pane_facade() {
    use kale::platform::appkit::mount_pane;

    let _mount = |ctx: &SetupContext| {
        let pane = mount_pane(&ctx.scope(), ctx.component_id(), Label::new("Pane"));
        let _ = pane.view();
        pane
    };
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

#[cfg(target_os = "ios")]
#[test]
fn uikit_subject_share_facade() {
    use kale::platform::uikit::{SubjectShareActivity, share_with_subject};

    let _share = || {
        let payload = ShareContent::text("Draft").with_url("https://kale.rs");
        let _ = share_with_subject(SubjectShareActivity::Mail, "Subject", payload);
    };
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
    use kale::platform::android::{
        ContentFrame, JavaObject, MountedView, mount_view, on_load_with_state,
        register_back_handler, register_scoped_back_handler,
    };

    // Compile-time facade check without starting an Android activity.
    let _activity_level = || register_back_handler(|| false);
    let _scoped = |ctx: &SetupContext| register_scoped_back_handler(ctx, || false);
    let _on_load = on_load_with_state;
    let _mount = |activity: JavaObject, parent: ContentFrame| -> MountedView {
        let mounted = mount_view(activity, parent, |ctx| {
            register_scoped_back_handler(ctx, || true);
            ctx.child(Label::new("Mounted Android screen"));
        });
        let _handled: bool = mounted.dispatch_back();
        mounted
    };
}

#[cfg(target_os = "android")]
#[test]
fn android_click_listener_facade() {
    use kale::platform::android::{JavaObject, register_scoped_click_listener};

    let _install = |ctx: &SetupContext, toolbar: &JavaObject| {
        register_scoped_click_listener(ctx, toolbar, "setNavigationOnClickListener", || {});
    };
}

#[cfg(target_os = "android")]
#[test]
fn android_host_child_facade() {
    use kale::platform::android::{host_child, pane};

    let _mount = |ctx: &SetupContext| {
        let child = host_child(ctx, Button::new("Child", || {}));
        let _: Option<kale::platform::android::JavaObject> = child.view();
        let viewport = host_child(ctx, pane(false, Label::new("Pane")));
        let _: Option<kale::platform::android::JavaObject> = viewport.view();
        (child, viewport)
    };
}

#[cfg(target_os = "android")]
#[test]
fn android_mount_pane_facade() {
    use kale::platform::android::mount_pane;

    let _mount = |ctx: &SetupContext| {
        let pane = mount_pane(&ctx.scope(), ctx.component_id(), false, Label::new("Pane"));
        let _ = pane.view();
        pane
    };
}

#[test]
fn deprecated_platform_back_handler_compat() {
    // Compatibility path remains callable on every target until removal in 0.8.0.
    let _compat = || {
        #[allow(deprecated)]
        <kale::DefaultPlatform as kale::widgets::Platform>::register_back_handler(|| false);
    };
}

#[cfg(any(target_os = "ios", target_os = "android"))]
#[test]
fn mobile_hosted_window_facade() {
    let _build = || Window::hosted("Inbox", Label::new("Mail"));
}

#[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
#[test]
fn desktop_window_facade() {
    use kale::desktop::DesktopWindow;

    let _build = |ctx: &SetupContext| {
        let minimum = ctx.create_signal(ContentBounds::new(360.0, 240.0));
        let focus = FocusHandle::new(ctx);
        Window::new("Inbox", Label::new("Mail"), 480.0, 320.0)
            .with_min_size(320.0, 200.0)
            .with_min_size_signal(minimum)
            .with_focus_handle(focus)
            .with_close_request(|| false)
    };
}

#[cfg(any(target_os = "linux", target_os = "windows"))]
#[test]
fn window_icon_support_facade() {
    use kale::desktop::{WindowIcon, WindowIconSupport};

    let _apply = |window: Window, pixels: Vec<u8>| {
        if Window::supports_window_icon() {
            window.with_icon(WindowIcon::rgba(1, 1, pixels))
        } else {
            window
        }
    };
}

#[test]
fn deprecated_window_controls_compat() {
    let _compat = |ctx: &SetupContext| {
        let minimum = ctx.create_signal(ContentBounds::new(360.0, 240.0));
        let focus = FocusHandle::new(ctx);
        #[allow(deprecated)]
        Window::new("Legacy", (), 480.0, 320.0)
            .min_size(320.0, 200.0)
            .min_size_signal(minimum)
            .focus_handle(focus)
            .icon(WindowIcon::rgba(1, 1, vec![255; 4]))
            .on_close_request(|| false)
    };
}

#[cfg(feature = "test-utils")]
#[test]
fn generic_window_capabilities_with_mock_platform() {
    use kale::testing::{MockPlatform, TestHarness};
    use kale::widgets::{DesktopWindow, HostedWindow, WindowIconSupport};

    fn inbox<P: Platform>(ctx: &mut SetupContext) {
        let bounds = ctx.use_context(&CONTENT_BOUNDS).unwrap();
        ctx.child(P::Label::new(move || {
            if bounds.read().width >= 560.0 {
                "Wide inbox"
            } else {
                "Compact inbox"
            }
            .to_owned()
        }));
    }

    fn mobile<P: Platform>(ctx: &mut SetupContext)
    where
        P::Window: HostedWindow,
    {
        ctx.child(P::Window::hosted("Inbox", inbox::<P>));
    }

    fn desktop<P: Platform>(ctx: &mut SetupContext)
    where
        P::Window: DesktopWindow + WindowIconSupport,
    {
        let focus = FocusHandle::new(ctx);
        let window = P::Window::new("Inbox", inbox::<P>, 480.0, 320.0)
            .with_min_size(400.0, 280.0)
            .with_focus_handle(focus)
            .with_close_request(|| false);
        let window = if P::Window::supports_window_icon() {
            window.with_icon(WindowIcon::rgba(1, 1, vec![255; 4]))
        } else {
            window
        };
        ctx.child(window);
    }

    let mobile_harness = TestHarness::new(mobile::<MockPlatform>);
    mobile_harness.set_content_bounds(ContentBounds::new(360.0, 640.0));
    assert!(mobile_harness.has_label("Compact inbox"));
    mobile_harness.set_content_bounds(ContentBounds::new(640.0, 360.0));
    assert!(mobile_harness.has_label("Wide inbox"));

    let desktop_harness = TestHarness::new(desktop::<MockPlatform>);
    assert!(desktop_harness.has_label("Compact inbox"));
    assert_eq!(
        desktop_harness.request_window_close_named("Inbox"),
        Some(false)
    );
}

#[cfg(target_os = "linux")]
#[test]
fn gtk_button() {
    use kale::platform::gtk::{button, native_view};

    let view = native_view(|_| gtk4::Button::new()).bind(button::PROP_LABEL, "GTK".to_owned());
    let _ = Stack::new().child(view);
}

#[cfg(any(target_os = "linux", all(target_os = "macos", feature = "gtk")))]
#[test]
fn gtk_mount_view_facade() {
    use kale::platform::gtk::gtk4;
    use kale::platform::gtk::{MountContainer, MountedView, mount_view};

    let _mount = |container: &gtk4::Box| -> MountedView {
        let mounted = mount_view(container, |ctx| {
            ctx.child(Label::new("Embedded GTK pane"));
        });
        let _widget: &gtk4::Widget = mounted.widget();
        let _alive: bool = mounted.is_mounted();
        mounted.set_lifecycle(AppLifecycle::Active);
        mounted
    };

    fn assert_container<C: MountContainer>() {}
    assert_container::<gtk4::Box>();
    assert_container::<gtk4::Stack>();
    assert_container::<gtk4::Frame>();
    assert_container::<gtk4::ScrolledWindow>();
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
