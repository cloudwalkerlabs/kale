use crate::inter_app::*;
use block2::RcBlock;
use futures::channel::oneshot;
use kale_core::SetupContext;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool};
use objc2::{AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{
    NSArray, NSCopying, NSDictionary, NSError, NSObject, NSObjectProtocol, NSSet, NSString, NSURL,
    NSUserActivity,
};
use objc2_ui_kit::{
    UIActivityItemSource, UIActivityType, UIActivityTypeAddToReadingList, UIActivityTypeAirDrop,
    UIActivityTypeAssignToContact, UIActivityTypeCollaborationCopyLink,
    UIActivityTypeCollaborationInviteWithLink, UIActivityTypeCopyToPasteboard, UIActivityTypeMail,
    UIActivityTypeMarkupAsPDF, UIActivityTypeMessage, UIActivityTypeOpenInIBooks,
    UIActivityTypePostToFacebook, UIActivityTypePostToFlickr, UIActivityTypePostToTencentWeibo,
    UIActivityTypePostToTwitter, UIActivityTypePostToVimeo, UIActivityTypePostToWeibo,
    UIActivityTypePrint, UIActivityTypeSaveToCameraRoll, UIActivityTypeSharePlay,
    UIActivityViewController, UIApplication, UIOpenURLContext, UISceneActivationState,
    UIViewController, UIWindowScene,
};
use std::cell::RefCell;
use std::sync::Mutex;

/// Built-in UIKit share-sheet activities that support an explicit subject via
/// `UIActivityItemSource::activityViewController:subjectForActivityType:`.
///
/// Only Apple Mail (`UIActivityTypeMail`) is supported because other built-in
/// UIKit activities (Messages, AirDrop, Copy, Print, Reading List, etc.) do not
/// expose a mail subject field.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum SubjectShareActivity {
    /// iOS Mail compose (`UIActivityTypeMail`).
    Mail,
}

impl SubjectShareActivity {
    /// Returns the UIKit `UIActivityType` constant for this activity.
    pub fn activity_type(self) -> &'static UIActivityType {
        match self {
            Self::Mail => unsafe { UIActivityTypeMail },
        }
    }
}

/// Presents a `UIActivityViewController` configured to supply `subject` to
/// `activity` via
/// `UIActivityItemSource::activityViewController:subjectForActivityType:`.
///
/// Validates `content` using the same rules as [`ExternalApps::share`], rejects
/// an empty or whitespace-only `subject`, preserves both `content.text`
/// (`NSString`) and `content.url` (`NSURL`) as separate activity items, and
/// excludes built-in non-mail `UIActivityType` values. Any optional
/// `content.title` hint on [`ShareContent`] is ignored in favor of `subject`.
///
/// Outcomes:
/// - `Ok(ShareOutcome::Completed)` when the user completes sharing with
///   `activity` (`UIActivityTypeMail`).
/// - `Ok(ShareOutcome::Cancelled)` when the user dismisses the share sheet or
///   cancels the draft. On simulators or devices without Apple Mail configured,
///   `UIActivityViewController` omits `UIActivityTypeMail` (UIKit does not
///   expose a pre-presentation check for `UIActivityTypeMail`), so dismissing
///   the sheet reports `ShareOutcome::Cancelled`.
/// - `Err(InterAppError::Unsupported)` if the user completes sharing with an
///   unexcluded third-party activity other than `activity`, where subject
///   delivery to `UIActivityTypeMail` cannot be guaranteed.
/// - `Err(InterAppError::Unavailable)` when called off the main thread or when
///   no presenting `UIViewController` is available.
/// - `Err(InterAppError::EmptyShareContent)` / `Err(InterAppError::InvalidUrl(_))`
///   for invalid payloads, or `Err(InterAppError::Native(_))` when `subject` is
///   empty or UIKit reports an `NSError`.
pub async fn share_with_subject(
    activity: SubjectShareActivity,
    subject: impl Into<String>,
    content: ShareContent,
) -> Result<ShareOutcome, InterAppError> {
    let subject = normalize_share_subject(subject.into())?;
    let content = normalize_share_content(content)?;
    let mtm = MainThreadMarker::new().ok_or(InterAppError::Unavailable)?;
    let presenter = topmost_presenter(mtm).ok_or(InterAppError::Unavailable)?;
    let items = build_subject_activity_items(activity, &subject, &content)?;
    let controller = unsafe {
        UIActivityViewController::initWithActivityItems_applicationActivities(
            UIActivityViewController::alloc(mtm),
            &items,
            None,
        )
    };
    controller.setExcludedActivityTypes(Some(&excluded_non_mail_activities()));
    let target_id = activity.activity_type().to_string();
    present_activity_controller(&presenter, &controller, move |chosen, completed, error| {
        classify_targeted_activity_completion(&target_id, chosen.as_deref(), completed, error)
    })
    .await
}

enum ActivityPayload {
    Text(Retained<NSString>),
    Url(Retained<NSURL>),
}

struct ActivityItemSourceIvars {
    payload: ActivityPayload,
    subject: Retained<NSString>,
    target_activity: SubjectShareActivity,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = AnyThread]
    #[name = "KaleActivityItemSource"]
    #[ivars = ActivityItemSourceIvars]
    struct KaleActivityItemSource;

    unsafe impl NSObjectProtocol for KaleActivityItemSource {}

    unsafe impl UIActivityItemSource for KaleActivityItemSource {
        #[unsafe(method_id(activityViewControllerPlaceholderItem:))]
        fn placeholder_item(
            &self,
            _activity_view_controller: &UIActivityViewController,
        ) -> Retained<AnyObject> {
            self.payload_object()
        }

        #[unsafe(method_id(activityViewController:itemForActivityType:))]
        fn item_for_activity_type(
            &self,
            _activity_view_controller: &UIActivityViewController,
            _activity_type: Option<&UIActivityType>,
        ) -> Option<Retained<AnyObject>> {
            Some(self.payload_object())
        }

        #[unsafe(method_id(activityViewController:subjectForActivityType:))]
        fn subject_for_activity_type(
            &self,
            _activity_view_controller: &UIActivityViewController,
            activity_type: Option<&UIActivityType>,
        ) -> Retained<NSString> {
            let target = self.ivars().target_activity.activity_type().to_string();
            let chosen = activity_type.map(|t| t.to_string());
            let subject = self.ivars().subject.to_string();
            NSString::from_str(subject_for_activity(&target, chosen.as_deref(), &subject))
        }
    }
);

impl KaleActivityItemSource {
    fn new(
        payload: ActivityPayload,
        subject: Retained<NSString>,
        target_activity: SubjectShareActivity,
    ) -> Retained<Self> {
        let this = Self::alloc().set_ivars(ActivityItemSourceIvars {
            payload,
            subject,
            target_activity,
        });
        unsafe { msg_send![super(this), init] }
    }

    fn payload_object(&self) -> Retained<AnyObject> {
        match &self.ivars().payload {
            ActivityPayload::Text(text) => text.clone().into_super().into_super(),
            ActivityPayload::Url(url) => url.clone().into_super().into_super(),
        }
    }
}

pub fn build_subject_activity_items(
    activity: SubjectShareActivity,
    subject: &str,
    content: &ShareContent,
) -> Result<Retained<NSArray<AnyObject>>, InterAppError> {
    let ns_subject = NSString::from_str(subject);
    let mut items: Vec<Retained<AnyObject>> = Vec::new();
    match (content.text.as_deref(), content.url.as_deref()) {
        (Some(text), maybe_url) => {
            let source = KaleActivityItemSource::new(
                ActivityPayload::Text(NSString::from_str(text)),
                ns_subject,
                activity,
            );
            items.push(source.into_super().into_super());
            if let Some(url) = maybe_url {
                let ns_url = NSURL::URLWithString(&NSString::from_str(url))
                    .ok_or_else(|| InterAppError::InvalidUrl(url.to_string()))?;
                items.push(ns_url.into_super().into_super());
            }
        }
        (None, Some(url)) => {
            let ns_url = NSURL::URLWithString(&NSString::from_str(url))
                .ok_or_else(|| InterAppError::InvalidUrl(url.to_string()))?;
            let source =
                KaleActivityItemSource::new(ActivityPayload::Url(ns_url), ns_subject, activity);
            items.push(source.into_super().into_super());
        }
        (None, None) => return Err(InterAppError::EmptyShareContent),
    }
    Ok(NSArray::from_retained_slice(&items))
}

fn excluded_non_mail_activities() -> Retained<NSArray<UIActivityType>> {
    // Include built-in non-mail UIActivityType values available on iOS 16.0+,
    // plus AddToHomeScreen (iOS 16.4+) by identifier string so the binary does
    // not require weak-linking a newer symbol.
    let mut excluded: Vec<Retained<UIActivityType>> = unsafe {
        [
            UIActivityTypePostToFacebook,
            UIActivityTypePostToTwitter,
            UIActivityTypePostToWeibo,
            UIActivityTypeMessage,
            UIActivityTypePrint,
            UIActivityTypeCopyToPasteboard,
            UIActivityTypeAssignToContact,
            UIActivityTypeSaveToCameraRoll,
            UIActivityTypeAddToReadingList,
            UIActivityTypePostToFlickr,
            UIActivityTypePostToVimeo,
            UIActivityTypePostToTencentWeibo,
            UIActivityTypeAirDrop,
            UIActivityTypeOpenInIBooks,
            UIActivityTypeMarkupAsPDF,
            UIActivityTypeSharePlay,
            UIActivityTypeCollaborationInviteWithLink,
            UIActivityTypeCollaborationCopyLink,
        ]
    }
    .into_iter()
    .map(|activity| activity.copy())
    .collect();
    excluded.push(NSString::from_str(
        "com.apple.UIKit.activity.AddToHomeScreen",
    ));
    NSArray::from_retained_slice(&excluded)
}

async fn present_activity_controller(
    presenter: &UIViewController,
    controller: &UIActivityViewController,
    map_outcome: impl Fn(Option<String>, bool, Option<String>) -> Result<ShareOutcome, InterAppError>
    + 'static,
) -> Result<ShareOutcome, InterAppError> {
    let (sender, receiver) = oneshot::channel();
    let sender = Mutex::new(Some(sender));
    let completion = RcBlock::new(
        move |activity: *mut UIActivityType,
              completed: Bool,
              _returned: *mut NSArray<AnyObject>,
              error: *mut NSError| {
            let chosen = unsafe { activity.as_ref() }.map(|a| a.to_string());
            let error = unsafe { error.as_ref() }.map(|err| err.localizedDescription().to_string());
            let outcome = map_outcome(chosen, completed.as_bool(), error);
            if let Some(sender) = sender.lock().unwrap().take() {
                let _ = sender.send(outcome);
            }
        },
    );
    unsafe {
        controller.setCompletionWithItemsHandler(RcBlock::as_ptr(&completion));
    }

    if let Some(popover) = controller.popoverPresentationController()
        && let Some(view) = presenter.view()
    {
        let bounds = view.bounds();
        popover.setSourceView(Some(&view));
        popover.setSourceRect(CGRect {
            origin: CGPoint {
                x: bounds.size.width * 0.5,
                y: bounds.size.height * 0.5,
            },
            size: CGSize::ZERO,
        });
    }

    presenter.presentViewController_animated_completion(controller, true, None);
    receiver.await.map_err(|_| InterAppError::Unavailable)?
}

thread_local! {
    static STARTUP: RefCell<Option<ActivationEvents>> = const { RefCell::new(None) };
    static SENDER: RefCell<Option<ActivationSender>> = const { RefCell::new(None) };
}

pub(crate) fn prepare() {
    let events = ActivationEvents::new();
    let sender = events.sender.clone();
    SENDER.with(|slot| slot.replace(Some(sender)));
    STARTUP.with(|slot| slot.replace(Some(events)));
}

pub(crate) fn install(ctx: &SetupContext) {
    let events = STARTUP.with(|slot| slot.take()).unwrap_or_else(|| {
        let events = ActivationEvents::new();
        SENDER.with(|slot| slot.replace(Some(events.sender.clone())));
        events
    });
    ExternalApps::install(ctx, UIKitBackend, events);
}

pub(crate) fn handle_url_contexts(contexts: &NSSet<UIOpenURLContext>) {
    SENDER.with(|slot| {
        let Some(sender) = slot.borrow().clone() else {
            return;
        };
        for context in contexts.iter() {
            if let Some(text) = context.URL().absoluteString() {
                sender.open_url(text.to_string());
            }
        }
    });
}

pub(crate) fn handle_user_activity(activity: &NSUserActivity) {
    let Some(url) = activity.webpageURL() else {
        return;
    };
    let Some(text) = url.absoluteString() else {
        return;
    };
    SENDER.with(|slot| {
        if let Some(sender) = slot.borrow().clone() {
            sender.open_url(text.to_string());
        }
    });
}

fn topmost_presenter(mtm: MainThreadMarker) -> Option<Retained<UIViewController>> {
    let app = UIApplication::sharedApplication(mtm);
    for scene in app.connectedScenes().iter() {
        if scene.activationState() != UISceneActivationState::ForegroundActive {
            continue;
        }
        let Ok(window_scene) = scene.downcast::<UIWindowScene>() else {
            continue;
        };
        let windows = window_scene.windows();
        let visible = || windows.iter().filter(|window| !window.isHidden());
        let Some(mut current) = visible()
            .find(|window| window.isKeyWindow())
            .or_else(|| visible().next())
            .and_then(|window| window.rootViewController())
        else {
            continue;
        };
        while let Some(presented) = current.presentedViewController() {
            current = presented;
        }
        // UIKit can ignore a presentation from a detached or dismissing
        // controller, leaving the completion handler waiting indefinitely.
        if !current.isBeingDismissed()
            && current
                .viewIfLoaded()
                .and_then(|view| view.window())
                .is_some()
        {
            return Some(current);
        }
    }
    None
}

struct UIKitBackend;

impl Backend for UIKitBackend {
    fn open_url(&self, url: String) -> Task<bool> {
        Box::pin(async move {
            let mtm = MainThreadMarker::new().ok_or(InterAppError::Unavailable)?;
            let ns_url = NSURL::URLWithString(&NSString::from_str(&url))
                .ok_or_else(|| InterAppError::InvalidUrl(url))?;
            let app = UIApplication::sharedApplication(mtm);
            let options: Retained<NSDictionary<NSString, AnyObject>> = NSDictionary::new();
            let (sender, receiver) = oneshot::channel();
            let sender = Mutex::new(Some(sender));
            let block = RcBlock::new(move |opened: Bool| {
                if let Some(sender) = sender.lock().unwrap().take() {
                    let _ = sender.send(opened.as_bool());
                }
            });
            unsafe {
                app.openURL_options_completionHandler(&ns_url, &options, Some(&block));
            }
            receiver.await.map_err(|_| InterAppError::Unavailable)
        })
    }

    fn share(&self, content: ShareContent) -> Task<ShareOutcome> {
        Box::pin(async move {
            let mtm = MainThreadMarker::new().ok_or(InterAppError::Unavailable)?;
            let presenter = topmost_presenter(mtm).ok_or(InterAppError::Unavailable)?;

            let mut items: Vec<Retained<AnyObject>> = Vec::new();
            if let Some(text) = content.text.as_deref() {
                items.push(NSString::from_str(text).into_super().into_super());
            }
            if let Some(url) = content.url.as_deref() {
                let ns_url = NSURL::URLWithString(&NSString::from_str(url))
                    .ok_or_else(|| InterAppError::InvalidUrl(url.to_string()))?;
                items.push(ns_url.into_super().into_super());
            }
            let array = NSArray::from_retained_slice(&items);
            let controller = unsafe {
                UIActivityViewController::initWithActivityItems_applicationActivities(
                    UIActivityViewController::alloc(mtm),
                    &array,
                    None,
                )
            };

            present_activity_controller(&presenter, &controller, |_chosen, completed, error| {
                if let Some(err) = error {
                    Err(InterAppError::Native(err))
                } else if completed {
                    Ok(ShareOutcome::Completed)
                } else {
                    Ok(ShareOutcome::Cancelled)
                }
            })
            .await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subject_activity_items_preserve_text_url_and_mail_subject() {
        let items = build_subject_activity_items(
            SubjectShareActivity::Mail,
            "Quarterly Update",
            &ShareContent::text("Draft body").with_url("https://kale.rs/docs"),
        )
        .unwrap();
        assert_eq!(items.len(), 2);

        let source = items
            .objectAtIndex(0)
            .downcast::<KaleActivityItemSource>()
            .expect("first item must be KaleActivityItemSource");
        let url = items
            .objectAtIndex(1)
            .downcast::<NSURL>()
            .expect("second item must preserve NSURL");
        assert_eq!(
            url.absoluteString().unwrap().to_string(),
            "https://kale.rs/docs"
        );
        assert_eq!(
            source
                .payload_object()
                .downcast::<NSString>()
                .expect("primary item must preserve NSString")
                .to_string(),
            "Draft body"
        );
        assert_eq!(source.ivars().subject.to_string(), "Quarterly Update");
        assert_eq!(source.ivars().target_activity.activity_type(), unsafe {
            UIActivityTypeMail
        });

        let url_only = build_subject_activity_items(
            SubjectShareActivity::Mail,
            "URL Draft",
            &ShareContent::url("https://kale.rs"),
        )
        .unwrap();
        assert_eq!(url_only.len(), 1);
        let url_source = url_only
            .objectAtIndex(0)
            .downcast::<KaleActivityItemSource>()
            .expect("URL-only payload must wrap NSURL in KaleActivityItemSource");
        assert_eq!(
            url_source
                .payload_object()
                .downcast::<NSURL>()
                .expect("URL-only payload must remain NSURL")
                .absoluteString()
                .unwrap()
                .to_string(),
            "https://kale.rs"
        );
    }

    #[test]
    fn excluded_non_mail_activities_keep_mail_allowed() {
        let excluded = excluded_non_mail_activities();
        let mail = unsafe { UIActivityTypeMail };
        let message = unsafe { UIActivityTypeMessage };
        assert!(excluded.iter().all(|ty| &*ty != mail));
        assert!(excluded.iter().any(|ty| &*ty == message));
    }
}
