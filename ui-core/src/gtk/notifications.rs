use crate::notifications::*;
use gtk4::{gio, glib, prelude::*};

pub(super) fn register(app: &gtk4::Application) -> OpenEvents {
    let events = OpenEvents::new();
    let sender = events.sender.clone();
    app.connect_startup(move |app| {
        let action = gio::SimpleAction::new("open-notification", Some(glib::VariantTy::STRING));
        let weak = app.downgrade();
        let sender = sender.clone();
        action.connect_activate(move |_, argument| {
            if let Some(id) = argument.and_then(|value| value.str()) {
                if sender.open(id)
                    && let Some(app) = weak.upgrade()
                {
                    app.activate();
                    if let Some(window) = app
                        .active_window()
                        .or_else(|| app.windows().into_iter().next())
                    {
                        window.present();
                    }
                }
            }
        });
        app.add_action(&action);
    });
    events
}

pub(super) struct Gtk(pub gtk4::Application);

impl Backend for Gtk {
    fn permission(&self, _: bool) -> Task<NotificationPermission> {
        Box::pin(async { Ok(NotificationPermission::Unknown) })
    }

    fn post(&self, id: NotificationId, content: NotificationContent) -> Task<()> {
        let notification = gio::Notification::new(&content.title);
        notification.set_body(Some(&content.body));
        let id = id.to_string();
        notification
            .set_default_action_and_target_value("app.open-notification", Some(&id.to_variant()));
        self.0.send_notification(Some(&id), &notification);
        Box::pin(async { Ok(()) })
    }

    fn withdraw(&self, id: NotificationId) -> Task<()> {
        self.0.withdraw_notification(&id.to_string());
        Box::pin(async { Ok(()) })
    }
}
