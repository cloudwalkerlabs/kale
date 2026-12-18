use crate::widgets::ContentBounds;
use crate::widgets::box_with_bounds::publication::PendingBounds;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
#[cfg(target_os = "macos")]
use objc2_foundation::NSDefaultRunLoopMode;
#[cfg(target_os = "ios")]
use objc2_foundation::NSRunLoopCommonModes;
use objc2_foundation::{NSArray, NSObject, NSRunLoop};
use reactive_core::{SetupContext, StoredSignal};

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ReactiveBoxBoundsPublisher"]
    #[ivars = PendingBounds]
    pub(crate) struct BoundsPublisher;

    impl BoundsPublisher {
        #[unsafe(method(publish:))]
        fn publish(&self, _: Option<&AnyObject>) {
            self.ivars().publish();
        }
    }
);

impl BoundsPublisher {
    pub(crate) fn new(
        ctx: &SetupContext,
        signal: StoredSignal<Option<ContentBounds>>,
        mtm: MainThreadMarker,
    ) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(PendingBounds::new(ctx, signal));
        let publisher: Retained<Self> = unsafe { msg_send![super(this), init] };
        ctx.on_cleanup({
            let publisher = publisher.clone();
            move || {
                // SAFETY: Cancels the selector queued by record.
                unsafe {
                    NSRunLoop::currentRunLoop().cancelPerformSelector_target_argument(
                        sel!(publish:),
                        publisher.as_ref(),
                        None,
                    );
                }
            }
        });
        publisher
    }

    pub(crate) fn record(&self, width: f32, height: f32) {
        if self.ivars().record(width, height) {
            // SAFETY: The mode globals are initialized by Foundation, and
            // the selector takes one optional object argument.
            unsafe {
                // AppKit waits until live resize tracking ends. UIKit can
                // publish between layout passes while a scroll view tracks.
                #[cfg(target_os = "macos")]
                let mode = NSDefaultRunLoopMode;
                #[cfg(target_os = "ios")]
                let mode = NSRunLoopCommonModes;
                NSRunLoop::currentRunLoop().performSelector_target_argument_order_modes(
                    sel!(publish:),
                    self.as_ref(),
                    None,
                    0,
                    &NSArray::from_slice(&[mode]),
                );
            }
        }
    }
}
