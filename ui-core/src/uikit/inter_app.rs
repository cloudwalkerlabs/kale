use crate::inter_app::*;
use block2::RcBlock;
use futures::channel::oneshot;
use kale_core::SetupContext;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool};
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{NSArray, NSDictionary, NSError, NSSet, NSString, NSURL, NSUserActivity};
use objc2_ui_kit::{
    UIActivityType, UIActivityViewController, UIApplication, UIOpenURLContext, UIViewController,
    UIWindowScene,
};
use std::cell::RefCell;
use std::sync::Mutex;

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
    let mut root: Option<Retained<UIViewController>> = None;
    for scene in app.connectedScenes().iter() {
        if let Ok(window_scene) = scene.downcast::<UIWindowScene>() {
            let windows = window_scene.windows();
            if let Some(window) = windows
                .iter()
                .find(|w| w.isKeyWindow())
                .or_else(|| windows.iter().next())
                && let Some(vc) = window.rootViewController()
            {
                root = Some(vc);
                break;
            }
        }
    }
    let mut current = root?;
    while let Some(presented) = current.presentedViewController() {
        current = presented;
    }
    Some(current)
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

            let (sender, receiver) = oneshot::channel();
            let sender = Mutex::new(Some(sender));
            let completion = RcBlock::new(
                move |_activity: *mut UIActivityType,
                      completed: Bool,
                      _returned: *mut NSArray<AnyObject>,
                      error: *mut NSError| {
                    let outcome = if let Some(err) = unsafe { error.as_ref() } {
                        Err(InterAppError::Native(
                            err.localizedDescription().to_string(),
                        ))
                    } else if completed.as_bool() {
                        Ok(ShareOutcome::Completed)
                    } else {
                        Ok(ShareOutcome::Cancelled)
                    };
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

            presenter.presentViewController_animated_completion(&controller, true, None);
            receiver.await.map_err(|_| InterAppError::Unavailable)?
        })
    }
}
