use crate::notifications::*;
use block2::{DynBlock, RcBlock};
use futures::channel::oneshot;
use kale_core::SetupContext;
use objc2::rc::Retained;
use objc2::runtime::{Bool, ProtocolObject};
use objc2::{AnyThread, DefinedClass, define_class, msg_send};
use objc2_foundation::{NSArray, NSBundle, NSError, NSObject, NSObjectProtocol, NSString};
use objc2_user_notifications::*;
#[cfg(target_os = "ios")]
use std::cell::RefCell;
use std::ptr::NonNull;
use std::sync::Mutex;

struct Receiver {
    sender: OpenSender,
    #[cfg(target_os = "ios")]
    last: Mutex<Option<(String, f64, bool)>>,
}

impl Receiver {
    fn receive(&self, response: &UNNotificationResponse, from_scene: bool) {
        if &*response.actionIdentifier() != unsafe { UNNotificationDefaultActionIdentifier } {
            return;
        }
        let notification = response.notification();
        let id = notification.request().identifier().to_string();
        // UIKit can report the same delivery through both the delegate and
        // the scene connection options. A replacement has a new delivery date.
        #[cfg(target_os = "ios")]
        {
            let date = notification.date().timeIntervalSinceReferenceDate();
            let mut last = self.last.lock().unwrap();
            if last.as_ref().is_some_and(|(previous, time, source)| {
                *previous == id && *time == date && *source != from_scene
            }) {
                last.take();
                return;
            }
            *last = Some((id.clone(), date, from_scene));
        }
        #[cfg(target_os = "macos")]
        let _ = from_scene;
        self.sender.open(&id);
    }
}

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "KaleNotificationDelegate"]
    #[ivars = Receiver]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl UNUserNotificationCenterDelegate for Delegate {
        #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
        fn receive(
            &self,
            _: &UNUserNotificationCenter,
            response: &UNNotificationResponse,
            done: &DynBlock<dyn Fn()>,
        ) {
            self.ivars().receive(response, false);
            done.call(());
        }

        #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
        fn present(
            &self,
            _: &UNUserNotificationCenter,
            _: &UNNotification,
            done: &DynBlock<dyn Fn(UNNotificationPresentationOptions)>,
        ) {
            done.call((
                UNNotificationPresentationOptions::Banner | UNNotificationPresentationOptions::List,
            ));
        }
    }
);

struct Apple {
    center: Option<Retained<UNUserNotificationCenter>>,
    _delegate: Retained<Delegate>,
}

fn start() -> (Apple, OpenEvents) {
    let events = OpenEvents::new();
    let delegate = Delegate::alloc().set_ivars(Receiver {
        sender: events.sender.clone(),
        #[cfg(target_os = "ios")]
        last: Mutex::new(None),
    });
    let delegate: Retained<Delegate> = unsafe { msg_send![super(delegate), init] };
    // An unbundled macOS executable has no notification identity.
    let center = NSBundle::mainBundle().bundleIdentifier().map(|_| {
        let center = UNUserNotificationCenter::currentNotificationCenter();
        center.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
        center
    });
    (
        Apple {
            center,
            _delegate: delegate,
        },
        events,
    )
}

#[cfg(target_os = "ios")]
thread_local! {
    static STARTUP: RefCell<Option<(Apple, OpenEvents)>> = const { RefCell::new(None) };
    // Retained separately so scene_response keeps working after install() takes
    // STARTUP (for example when iOS disconnects and later reconnects a scene).
    static DELEGATE: RefCell<Option<Retained<Delegate>>> = const { RefCell::new(None) };
}

#[cfg(target_os = "ios")]
pub fn prepare() {
    let (apple, events) = start();
    DELEGATE.with(|slot| slot.replace(Some(apple._delegate.clone())));
    STARTUP.with(|slot| slot.replace(Some((apple, events))));
}

#[cfg(target_os = "ios")]
pub fn scene_response(response: &UNNotificationResponse) {
    DELEGATE.with(|slot| {
        if let Some(delegate) = &*slot.borrow() {
            delegate.ivars().receive(response, true);
        }
    });
}

pub fn install(ctx: &SetupContext) {
    #[cfg(target_os = "ios")]
    let (apple, events) = STARTUP.with(|slot| slot.take()).unwrap_or_else(|| {
        let (apple, events) = start();
        DELEGATE.with(|slot| slot.replace(Some(apple._delegate.clone())));
        (apple, events)
    });
    #[cfg(target_os = "macos")]
    let (apple, events) = start();
    Notifications::install(ctx, apple, events);
}

fn completion<T: Send + 'static>() -> (impl Fn(T) + Send + Sync, oneshot::Receiver<T>) {
    let (sender, receiver) = oneshot::channel();
    let sender = Mutex::new(Some(sender));
    (
        move |value| {
            if let Some(sender) = sender.lock().unwrap().take() {
                let _ = sender.send(value);
            }
        },
        receiver,
    )
}

fn result(error: *mut NSError) -> Result<(), NotificationError> {
    // The error is borrowed for the duration of the system completion block.
    match unsafe { error.as_ref() } {
        Some(error) => Err(NotificationError::Native(
            error.localizedDescription().to_string(),
        )),
        None => Ok(()),
    }
}

impl Backend for Apple {
    fn permission(&self, request: bool) -> Task<NotificationPermission> {
        let center = self.center.clone();
        Box::pin(async move {
            let center = center.ok_or(NotificationError::Unavailable)?;
            if request {
                let (finish, receiver) = completion();
                let block = RcBlock::new(move |_: Bool, error: *mut NSError| finish(result(error)));
                center.requestAuthorizationWithOptions_completionHandler(
                    UNAuthorizationOptions::Alert,
                    &block,
                );
                receiver
                    .await
                    .map_err(|_| NotificationError::Unavailable)??;
            }
            let (finish, receiver) = completion();
            let block = RcBlock::new(move |settings: NonNull<UNNotificationSettings>| {
                let status = unsafe { settings.as_ref() }.authorizationStatus();
                finish(match status {
                    UNAuthorizationStatus::Denied => NotificationPermission::Denied,
                    UNAuthorizationStatus::NotDetermined => NotificationPermission::NotDetermined,
                    UNAuthorizationStatus::Authorized
                    | UNAuthorizationStatus::Provisional
                    | UNAuthorizationStatus::Ephemeral => NotificationPermission::Granted,
                    _ => NotificationPermission::Unknown,
                });
            });
            center.getNotificationSettingsWithCompletionHandler(&block);
            receiver.await.map_err(|_| NotificationError::Unavailable)
        })
    }

    fn post(&self, id: NotificationId, content: NotificationContent) -> Task<()> {
        let center = self.center.clone();
        let permission = self.permission(false);
        Box::pin(async move {
            let center = center.ok_or(NotificationError::Unavailable)?;
            if matches!(
                permission.await?,
                NotificationPermission::Denied | NotificationPermission::NotDetermined
            ) {
                return Err(NotificationError::Denied);
            }
            let native = UNMutableNotificationContent::new();
            native.setTitle(&NSString::from_str(&content.title));
            native.setBody(&NSString::from_str(&content.body));
            let identifier = NSString::from_str(&id.to_string());
            let request = UNNotificationRequest::requestWithIdentifier_content_trigger(
                &identifier,
                &native,
                None,
            );
            let (finish, receiver) = completion();
            let block = RcBlock::new(move |error: *mut NSError| finish(result(error)));
            center.removeDeliveredNotificationsWithIdentifiers(&NSArray::from_retained_slice(&[
                identifier,
            ]));
            center.addNotificationRequest_withCompletionHandler(&request, Some(&block));
            receiver.await.map_err(|_| NotificationError::Unavailable)?
        })
    }

    fn withdraw(&self, id: NotificationId) -> Task<()> {
        let center = self.center.clone();
        Box::pin(async move {
            let center = center.ok_or(NotificationError::Unavailable)?;
            let ids = NSArray::from_retained_slice(&[NSString::from_str(&id.to_string())]);
            center.removePendingNotificationRequestsWithIdentifiers(&ids);
            center.removeDeliveredNotificationsWithIdentifiers(&ids);
            Ok(())
        })
    }
}
