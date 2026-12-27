use crate::inter_app::*;
use kale_core::SetupContext;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSApplication, NSApplicationDelegate, NSSharingServicePicker, NSWorkspace};
use objc2_foundation::{
    NSArray, NSObject, NSObjectProtocol, NSPoint, NSRect, NSRectEdge, NSSize, NSString, NSURL,
};

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "KaleAppKitDelegate"]
    #[ivars = ActivationSender]
    pub(super) struct KaleAppKitDelegate;

    unsafe impl NSObjectProtocol for KaleAppKitDelegate {}

    unsafe impl NSApplicationDelegate for KaleAppKitDelegate {
        #[unsafe(method(application:openURLs:))]
        fn application_open_urls(&self, _application: &NSApplication, urls: &NSArray<NSURL>) {
            for url in urls.iter() {
                if let Some(text) = url.absoluteString() {
                    self.ivars().open_url(text.to_string());
                }
            }
        }
    }
);

pub(super) fn install(
    ctx: &SetupContext,
    app: &NSApplication,
    mtm: MainThreadMarker,
) -> Retained<KaleAppKitDelegate> {
    let events = ActivationEvents::new();
    let delegate = KaleAppKitDelegate::alloc(mtm).set_ivars(events.sender.clone());
    let delegate: Retained<KaleAppKitDelegate> = unsafe { msg_send![super(delegate), init] };
    app.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    ExternalApps::install(ctx, AppKitBackend, events);
    delegate
}

struct AppKitBackend;

impl Backend for AppKitBackend {
    fn open_url(&self, url: String) -> Task<bool> {
        Box::pin(async move {
            let Some(ns_url) = NSURL::URLWithString(&NSString::from_str(&url)) else {
                return Err(InterAppError::InvalidUrl(url));
            };
            let opened = NSWorkspace::sharedWorkspace().openURL(&ns_url);
            Ok(opened)
        })
    }

    fn share(&self, content: ShareContent) -> Task<ShareOutcome> {
        Box::pin(async move {
            let mtm = MainThreadMarker::new().ok_or(InterAppError::Unavailable)?;
            let app = NSApplication::sharedApplication(mtm);
            let window = app
                .keyWindow()
                .or_else(|| app.mainWindow())
                .or_else(|| app.windows().iter().next())
                .ok_or(InterAppError::Unavailable)?;
            let view = window.contentView().ok_or(InterAppError::Unavailable)?;

            let mut items: Vec<Retained<AnyObject>> = Vec::new();
            if let Some(text) = content.text.as_deref() {
                let s: Retained<AnyObject> = NSString::from_str(text).into_super().into_super();
                items.push(s);
            }
            if let Some(url) = content.url.as_deref() {
                let ns_url = NSURL::URLWithString(&NSString::from_str(url))
                    .ok_or_else(|| InterAppError::InvalidUrl(url.to_string()))?;
                let obj: Retained<AnyObject> = ns_url.into_super().into_super();
                items.push(obj);
            }
            let array = NSArray::from_retained_slice(&items);
            let picker = unsafe {
                NSSharingServicePicker::initWithItems(NSSharingServicePicker::alloc(), &array)
            };
            let bounds = view.bounds();
            let anchor = NSRect::new(
                NSPoint::new(bounds.size.width * 0.5, bounds.size.height * 0.5),
                NSSize::new(1.0, 1.0),
            );
            picker.showRelativeToRect_ofView_preferredEdge(anchor, &view, NSRectEdge::NSMinYEdge);
            Ok(ShareOutcome::Dispatched)
        })
    }
}
