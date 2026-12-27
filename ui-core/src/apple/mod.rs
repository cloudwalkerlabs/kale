/// Generate Apple platform `Prop` statics from a compact property list.
#[macro_export]
macro_rules! apple_view_props {
    ($component:ident on $view:ident { $vis:vis $name:ident : String ; $($rest:tt)* }) => {
        ::paste::paste! {
            $vis static [<PROP_ $name:upper>]: $crate::Prop<$component, objc2::rc::Retained<$view>, String> =
                $crate::Prop::new(|view, value| {
                    view.[<set $name:camel>](
                        &::objc2_foundation::NSString::from_str(&value)
                    );
                });
        }
        $crate::apple_view_props!($component on $view { $($rest)* });
    };
    ($component:ident on $view:ident { $vis:vis $name:ident : $ty:ty ; $($rest:tt)* }) => {
        ::paste::paste! {
            $vis static [<PROP_ $name:upper>]: $crate::Prop<$component, objc2::rc::Retained<$view>, $ty> =
                $crate::Prop::new(|view, value| {
                    view.[<set $name:camel>](value);
                });
        }
        $crate::apple_view_props!($component on $view { $($rest)* });
    };
    ($component:ident on $view:ident { }) => {};
}

pub(crate) mod action_target;
pub(crate) mod app_loop;
pub(crate) mod bounds;
pub(crate) mod notifications;
mod permissions;

pub(crate) mod cg_canvas;

pub(crate) mod rich_text;

pub(crate) fn provide_locale(ctx: &kale_core::SetupContext) {
    use crate::widgets::LOCALE;
    use objc2_foundation::{
        NSCurrentLocaleDidChangeNotification, NSLocale, NSNotification, NSNotificationCenter,
        NSOperationQueue,
    };
    use std::ptr::NonNull;

    fn current() -> String {
        NSLocale::currentLocale()
            .localeIdentifier()
            .to_string()
            .replace('_', "-")
    }

    let locale = ctx.provide_context(&LOCALE, current());
    let center = NSNotificationCenter::defaultCenter();
    let changed = block2::RcBlock::new(move |_: NonNull<NSNotification>| {
        locale.update_if_changes(current());
    });
    // Locale notifications can originate off the UI thread.
    let observer = unsafe {
        center.addObserverForName_object_queue_usingBlock(
            Some(NSCurrentLocaleDidChangeNotification),
            None,
            Some(&NSOperationQueue::mainQueue()),
            &changed,
        )
    };
    ctx.on_cleanup(move || unsafe { center.removeObserver(observer.as_ref()) });
}
