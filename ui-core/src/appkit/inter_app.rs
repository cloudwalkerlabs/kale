use crate::inter_app::*;
use futures::channel::oneshot;
use kale_core::SetupContext;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSApplication, NSApplicationDelegate, NSSharingContentScope, NSSharingService,
    NSSharingServiceDelegate, NSSharingServiceName, NSSharingServiceNameComposeEmail,
    NSSharingServicePicker, NSWindow, NSWorkspace,
};
use objc2_foundation::{
    NSArray, NSCocoaErrorDomain, NSError, NSObject, NSObjectProtocol, NSPoint, NSRect, NSRectEdge,
    NSSize, NSString, NSURL, NSUserCancelledError,
};
use std::cell::RefCell;
use std::ptr::NonNull;

/// Built-in AppKit sharing activities that support an explicit subject via
/// `NSSharingService::setSubject`.
///
/// Only macOS Mail compose (`NSSharingServiceNameComposeEmail`) consumes
/// `NSSharingService::setSubject` to populate a draft's subject field. Other
/// AppKit sharing services (such as Messages, AirDrop, Notes, Safari Reading
/// List, CloudSharing, and arbitrary `NSSharingServicePicker` targets) do not
/// guarantee subject delivery and are intentionally excluded.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum SubjectShareActivity {
    /// macOS Mail compose (`NSSharingServiceNameComposeEmail`).
    ComposeEmail,
}

impl SubjectShareActivity {
    /// Returns the AppKit `NSSharingServiceName` constant for this activity.
    pub fn service_name(self) -> &'static NSSharingServiceName {
        match self {
            Self::ComposeEmail => unsafe { NSSharingServiceNameComposeEmail },
        }
    }
}

/// Returns whether `activity` is currently available on this Mac and can
/// perform with `content`.
///
/// Validates `content` using the same rules as [`ExternalApps::share`], then
/// queries `NSSharingService::sharingServiceNamed` and
/// `NSSharingService::canPerformWithItems`. Returns
/// [`InterAppError::Unavailable`] when called off the main thread.
pub fn can_share_with_subject(
    activity: SubjectShareActivity,
    content: &ShareContent,
) -> Result<bool, InterAppError> {
    let _mtm = MainThreadMarker::new().ok_or(InterAppError::Unavailable)?;
    let content = normalize_share_content(content.clone())?;
    let items = build_share_items(&content)?;
    let Some(service) = NSSharingService::sharingServiceNamed(activity.service_name()) else {
        return Ok(false);
    };
    Ok(unsafe { service.canPerformWithItems(Some(&items)) })
}

/// Shares `content` through `activity` with an explicit required `subject`.
///
/// Uses `NSSharingService::sharingServiceNamed` and
/// `NSSharingService::setSubject`, preserving both `content.text` (`NSString`)
/// and `content.url` (`NSURL`) as separate Cocoa share items. Any optional
/// `content.title` hint on [`ShareContent`] is ignored in favor of `subject`.
///
/// Outcomes:
/// - `Ok(ShareOutcome::Completed)` when `NSSharingServiceDelegate` reports
///   `sharingService:didShareItems:`.
/// - `Ok(ShareOutcome::Cancelled)` when `NSSharingServiceDelegate` reports
///   `NSUserCancelledError` in `NSCocoaErrorDomain`.
/// - `Err(InterAppError::Unavailable)` when called off the main thread, when
///   `NSSharingService::sharingServiceNamed` returns `None`, or when
///   `canPerformWithItems:` returns `false`.
/// - `Err(InterAppError::EmptyShareContent)` / `Err(InterAppError::InvalidUrl(_))`
///   for invalid payloads, or `Err(InterAppError::Native(_))` when `subject` is
///   empty or AppKit reports a sharing error.
pub async fn share_with_subject(
    activity: SubjectShareActivity,
    subject: impl Into<String>,
    content: ShareContent,
) -> Result<ShareOutcome, InterAppError> {
    let subject = normalize_share_subject(subject.into())?;
    let content = normalize_share_content(content)?;
    let mtm = MainThreadMarker::new().ok_or(InterAppError::Unavailable)?;
    let items = build_share_items(&content)?;
    let service = NSSharingService::sharingServiceNamed(activity.service_name());
    perform_subject_service(mtm, service, &subject, &items).await
}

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

struct SharingServiceDelegateIvars {
    sender: RefCell<Option<oneshot::Sender<Result<ShareOutcome, InterAppError>>>>,
    source_window: Option<Retained<NSWindow>>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "KaleSharingServiceDelegate"]
    #[ivars = SharingServiceDelegateIvars]
    struct KaleSharingServiceDelegate;

    unsafe impl NSObjectProtocol for KaleSharingServiceDelegate {}

    unsafe impl NSSharingServiceDelegate for KaleSharingServiceDelegate {
        #[unsafe(method(sharingService:didShareItems:))]
        unsafe fn did_share_items(&self, _sharing_service: &NSSharingService, _items: &NSArray) {
            self.finish(Ok(ShareOutcome::Completed));
        }

        #[unsafe(method(sharingService:didFailToShareItems:error:))]
        unsafe fn did_fail_to_share_items(
            &self,
            _sharing_service: &NSSharingService,
            _items: &NSArray,
            error: &NSError,
        ) {
            self.finish(classify_sharing_error(error));
        }

        #[unsafe(method_id(sharingService:sourceWindowForShareItems:sharingContentScope:))]
        unsafe fn source_window_for_share_items(
            &self,
            _sharing_service: &NSSharingService,
            _items: &NSArray,
            _sharing_content_scope: NonNull<NSSharingContentScope>,
        ) -> Option<Retained<NSWindow>> {
            self.ivars().source_window.clone()
        }
    }
);

impl KaleSharingServiceDelegate {
    fn new(
        mtm: MainThreadMarker,
        sender: oneshot::Sender<Result<ShareOutcome, InterAppError>>,
        source_window: Option<Retained<NSWindow>>,
    ) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(SharingServiceDelegateIvars {
            sender: RefCell::new(Some(sender)),
            source_window,
        });
        unsafe { msg_send![super(this), init] }
    }

    fn finish(&self, outcome: Result<ShareOutcome, InterAppError>) {
        if let Some(sender) = self.ivars().sender.borrow_mut().take() {
            let _ = sender.send(outcome);
        }
    }
}

struct DelegateGuard {
    service: Retained<NSSharingService>,
    _delegate: Retained<KaleSharingServiceDelegate>,
}

impl Drop for DelegateGuard {
    fn drop(&mut self) {
        self.service.setDelegate(None);
    }
}

fn active_window(mtm: MainThreadMarker) -> Option<Retained<NSWindow>> {
    let app = NSApplication::sharedApplication(mtm);
    app.keyWindow()
        .or_else(|| app.mainWindow())
        .or_else(|| app.windows().iter().next())
}

fn build_share_items(
    content: &ShareContent,
) -> Result<Retained<NSArray<AnyObject>>, InterAppError> {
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
    Ok(NSArray::from_retained_slice(&items))
}

fn classify_sharing_error(error: &NSError) -> Result<ShareOutcome, InterAppError> {
    if &*error.domain() == unsafe { NSCocoaErrorDomain } && error.code() == NSUserCancelledError {
        Ok(ShareOutcome::Cancelled)
    } else {
        Err(InterAppError::Native(
            error.localizedDescription().to_string(),
        ))
    }
}

async fn perform_subject_service(
    mtm: MainThreadMarker,
    service: Option<Retained<NSSharingService>>,
    subject: &str,
    items: &NSArray<AnyObject>,
) -> Result<ShareOutcome, InterAppError> {
    let service = service.ok_or(InterAppError::Unavailable)?;
    if !unsafe { service.canPerformWithItems(Some(items)) } {
        return Err(InterAppError::Unavailable);
    }
    service.setSubject(Some(&NSString::from_str(subject)));
    let (sender, receiver) = oneshot::channel();
    let delegate = KaleSharingServiceDelegate::new(mtm, sender, active_window(mtm));
    service.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    let _guard = DelegateGuard {
        service: service.clone(),
        _delegate: delegate,
    };
    unsafe {
        service.performWithItems(items);
    }
    receiver.await.map_err(|_| InterAppError::Unavailable)?
}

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
            let window = active_window(mtm).ok_or(InterAppError::Unavailable)?;
            let view = window.contentView().ok_or(InterAppError::Unavailable)?;

            let array = build_share_items(&content)?;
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

#[cfg(feature = "test-utils")]
#[doc(hidden)]
pub mod __test_support {
    use super::*;

    pub fn build_items(
        content: ShareContent,
    ) -> Result<Retained<NSArray<AnyObject>>, InterAppError> {
        let content = normalize_share_content(content)?;
        build_share_items(&content)
    }

    pub fn prepare_service(
        activity: SubjectShareActivity,
        subject: &str,
        content: ShareContent,
    ) -> Result<(Retained<NSSharingService>, Retained<NSArray<AnyObject>>), InterAppError> {
        let subject = normalize_share_subject(subject.to_string())?;
        let content = normalize_share_content(content)?;
        let _mtm = MainThreadMarker::new().ok_or(InterAppError::Unavailable)?;
        let items = build_share_items(&content)?;
        let service = NSSharingService::sharingServiceNamed(activity.service_name())
            .ok_or(InterAppError::Unavailable)?;
        service.setSubject(Some(&NSString::from_str(&subject)));
        Ok((service, items))
    }

    pub async fn perform_with_service(
        service: Option<Retained<NSSharingService>>,
        subject: impl Into<String>,
        content: ShareContent,
    ) -> Result<ShareOutcome, InterAppError> {
        let subject = normalize_share_subject(subject.into())?;
        let content = normalize_share_content(content)?;
        let mtm = MainThreadMarker::new().ok_or(InterAppError::Unavailable)?;
        let items = build_share_items(&content)?;
        perform_subject_service(mtm, service, &subject, &items).await
    }

    pub fn classify_error(error: &NSError) -> Result<ShareOutcome, InterAppError> {
        classify_sharing_error(error)
    }

    /// Attaches a real `KaleSharingServiceDelegate` and returns a pending future
    /// without invoking `performWithItems:`, so tests can verify delegate
    /// detachment when a pending share future is dropped.
    pub async fn await_attached_delegate(
        service: Retained<NSSharingService>,
    ) -> Result<ShareOutcome, InterAppError> {
        let mtm = MainThreadMarker::new().ok_or(InterAppError::Unavailable)?;
        let (sender, receiver) = oneshot::channel();
        let delegate = KaleSharingServiceDelegate::new(mtm, sender, active_window(mtm));
        service.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
        let _guard = DelegateGuard {
            service,
            _delegate: delegate,
        };
        receiver.await.map_err(|_| InterAppError::Unavailable)?
    }
}
