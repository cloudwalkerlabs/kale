use crate::widgets::{COLOR_SCHEME, ColorScheme};
use kale_core::{ContextKey, SetupContext, Signal, StoredSignal};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSAppearance, NSAppearanceNameAqua, NSAppearanceNameDarkAqua};
use objc2_foundation::{
    NSArray, NSDictionary, NSKeyValueChangeKey, NSKeyValueObservingOptions, NSObject,
    NSObjectNSKeyValueObserverRegistration, NSObjectProtocol, NSString,
};
use std::ffi::c_void;

pub(super) static APPEARANCE: ContextKey<Retained<NSAppearance>> = ContextKey::new();
pub(super) static APPEARANCE_OVERRIDE: ContextKey<Option<ColorScheme>> = ContextKey::new();

pub(super) fn appearance_for_scheme(scheme: ColorScheme) -> Option<Retained<NSAppearance>> {
    let name = unsafe {
        match scheme {
            ColorScheme::Light => NSAppearanceNameAqua,
            ColorScheme::Dark => NSAppearanceNameDarkAqua,
        }
    };
    NSAppearance::appearanceNamed(name)
}

pub(super) fn provide(
    ctx: &SetupContext,
    appearance: Retained<NSAppearance>,
) -> StoredSignal<Retained<NSAppearance>> {
    let scheme = ctx.provide_context(&COLOR_SCHEME, color_scheme(&appearance));
    let appearance = ctx.provide_context(&APPEARANCE, appearance);
    let native = appearance.clone();
    ctx.create_effect(move |_, _| {
        scheme.update_if_changes(color_scheme(&native.read()));
    });
    appearance
}

fn color_scheme(appearance: &NSAppearance) -> ColorScheme {
    // AppKit owns both global appearance names for the lifetime of the process.
    let (light, dark) = unsafe { (NSAppearanceNameAqua, NSAppearanceNameDarkAqua) };
    let names = NSArray::from_slice(&[light, dark]);
    if appearance
        .bestMatchFromAppearancesWithNames(&names)
        .as_deref()
        == Some(dark)
    {
        ColorScheme::Dark
    } else {
        ColorScheme::Light
    }
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Box<dyn Fn()>]
    #[name = "KaleAppearanceObserver"]
    struct AppearanceObserver;

    unsafe impl NSObjectProtocol for AppearanceObserver {}

    impl AppearanceObserver {
        #[unsafe(method(observeValueForKeyPath:ofObject:change:context:))]
        fn changed(
            &self,
            _: Option<&NSString>,
            _: Option<&AnyObject>,
            _: Option<&NSDictionary<NSKeyValueChangeKey, AnyObject>>,
            _: *mut c_void,
        ) {
            (self.ivars())();
        }
    }
);

pub(crate) fn watch(
    ctx: &SetupContext,
    owner: Retained<NSObject>,
    current: impl Fn() -> Retained<NSAppearance> + 'static,
) {
    let appearance = provide(ctx, current());
    let mtm = MainThreadMarker::new().expect("appearance observer on main thread");
    let observer = AppearanceObserver::alloc(mtm).set_ivars(Box::new(move || {
        appearance.update_if_changes(current());
    }));
    let observer: Retained<AppearanceObserver> = unsafe { msg_send![super(observer), init] };
    let path = NSString::from_str("effectiveAppearance");
    // Register on the main thread and retain both participants until removal.
    unsafe {
        owner.addObserver_forKeyPath_options_context(
            &observer,
            &path,
            NSKeyValueObservingOptions::New,
            std::ptr::null_mut(),
        );
    }
    ctx.on_cleanup(move || unsafe { owner.removeObserver_forKeyPath(&observer, &path) });
}
