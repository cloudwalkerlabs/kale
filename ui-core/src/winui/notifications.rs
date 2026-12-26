use super::notifications_bindings::*;
use crate::notifications::*;
use kale_core::SetupContext;
use std::cell::RefCell;
use windows::Foundation::TypedEventHandler;
use windows_core::{HSTRING, Interface};

thread_local! {
    static REGISTRATION: RefCell<Option<Result<Registration, NotificationError>>> =
        const { RefCell::new(None) };
}

pub(super) fn install(ctx: &SetupContext) {
    let events = OpenEvents::new();
    let backend = Windows {
        sender: events.sender.clone(),
    };
    Notifications::install(ctx, backend, events);
}

pub(super) fn shutdown() {
    REGISTRATION.with(|slot| {
        slot.borrow_mut().take();
    });
}

struct Windows {
    sender: OpenSender,
}

struct Registration {
    manager: AppNotificationManager,
    token: i64,
}

impl Registration {
    fn register(sender: OpenSender) -> windows_core::Result<Self> {
        let manager = AppNotificationManager::Default()?;
        let listener =
            TypedEventHandler::<AppNotificationManager, AppNotificationActivatedEventArgs>::new({
                let sender = sender.clone();
                move |_, args| {
                    if let Some(args) = args.as_ref() {
                        sender.open(&args.Argument()?.to_string());
                    }
                    Ok(())
                }
            });
        // Register the listener first so a running process gets the tap.
        let token = manager.NotificationInvoked(&listener)?;
        if let Err(error) = manager.Register() {
            let _ = manager.RemoveNotificationInvoked(token);
            return Err(error);
        }
        let registration = Self { manager, token };
        let launch = AppInstance::GetCurrent()?.GetActivatedEventArgs()?;
        if launch.Kind()? == ExtendedActivationKind::AppNotification {
            let args = launch.Data()?.cast::<AppNotificationActivatedEventArgs>()?;
            sender.open(&args.Argument()?.to_string());
        }
        Ok(registration)
    }
}

impl Drop for Registration {
    fn drop(&mut self) {
        let _ = self.manager.RemoveNotificationInvoked(self.token);
        let _ = self.manager.Unregister();
    }
}

impl Windows {
    fn manager(&self) -> Result<AppNotificationManager, NotificationError> {
        if let Some(existing) = REGISTRATION.with(|slot| {
            slot.borrow().as_ref().map(|entry| {
                entry
                    .as_ref()
                    .map(|registration| registration.manager.clone())
                    .map_err(Clone::clone)
            })
        }) {
            return existing;
        }
        let created = Registration::register(self.sender.clone()).map_err(|error| {
            if error.code() == windows::Win32::Foundation::REGDB_E_CLASSNOTREG {
                return NotificationError::Native(
                    "Windows App Runtime Singleton package required for notifications".into(),
                );
            }
            native(error)
        });
        let result = created
            .as_ref()
            .map(|registration| registration.manager.clone())
            .map_err(Clone::clone);
        REGISTRATION.with(|slot| {
            *slot.borrow_mut() = Some(created);
        });
        result
    }
}

fn native(error: windows_core::Error) -> NotificationError {
    NotificationError::Native(error.to_string())
}

fn xml(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&apos;"),
            '\t' | '\n' | '\r' => escaped.push(ch),
            ch if matches!(ch as u32, 0x00..=0x08 | 0x0B | 0x0C | 0x0E..=0x1F) => {}
            ch => escaped.push(ch),
        }
    }
    escaped
}

impl Backend for Windows {
    fn start(&self) {
        // Register only for apps that use the service. Registration also
        // installs the unpackaged app's activation server on the machine.
        let _ = self.manager();
    }

    fn permission(&self, _: bool) -> Task<NotificationPermission> {
        let manager = self.manager();
        Box::pin(async move {
            let setting = manager?.Setting().map_err(native)?;
            Ok(if setting == AppNotificationSetting::Enabled {
                NotificationPermission::Granted
            } else {
                NotificationPermission::Denied
            })
        })
    }

    fn post(&self, id: NotificationId, content: NotificationContent) -> Task<()> {
        let manager = self.manager();
        Box::pin(async move {
            let manager = manager?;
            if manager.Setting().map_err(native)? != AppNotificationSetting::Enabled {
                return Err(NotificationError::Denied);
            }
            let payload = format!(
                r#"<toast launch="{id}"><visual><binding template="ToastGeneric"><text>{}</text><text>{}</text></binding></visual></toast>"#,
                xml(&content.title),
                xml(&content.body)
            );
            let notification =
                AppNotification::CreateInstance(&HSTRING::from(payload)).map_err(native)?;
            let tag = HSTRING::from(id.to_string());
            notification.SetTag(&tag).map_err(native)?;
            manager
                .RemoveByTagAsync(&tag)
                .map_err(native)?
                .await
                .map_err(native)?;
            manager.Show(&notification).map_err(native)
        })
    }

    fn withdraw(&self, id: NotificationId) -> Task<()> {
        let manager = self.manager();
        Box::pin(async move {
            manager?
                .RemoveByTagAsync(&HSTRING::from(id.to_string()))
                .map_err(native)?
                .await
                .map_err(native)
        })
    }
}
