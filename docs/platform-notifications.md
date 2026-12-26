# Local notifications and app activation

Implementation notes for [#91](https://github.com/cloudwalkerlabs/kale/issues/91).

Start with **a reactive binding for immediate local notifications**. The [JMAP handoff](jmap-framework-handoff.md) gives us a concrete test. A mailbox signal describes the notification to send when new mail arrives. Reading the mail elsewhere clears it. Tapping the notification opens the right mailbox even after the process exits.

Keep this service independent of windows, widgets and the desktop tray. The OS owns the notification after submission. The app owns the meaning of a tap. Background execution, push registration and scheduled delivery need separate contracts. An app can post when it has execution time, and the OS can subsequently launch it in response to a tap.

## Rust API

Use one app-scoped handle, available through `kale::use_notifications(ctx)` in the same style as `use_file_picker`. Keep the shared types in `kale-ui-core` and the platform adapters beside the existing app entry points. The primary API is `bind`. The same handle provides explicit permission requests, tap handling and low-level posting.

```rust
pub struct NotificationContent {
    pub revision: u64,
    pub title: String,
    pub body: String,
}

impl Notifications {
    pub fn bind(
        &self,
        ctx: &SetupContext,
        id: NotificationId,
        desired: impl Signal<Value = Option<NotificationContent>> + 'static,
        last_submitted: Option<u64>,
        on_result: impl FnMut(Result<Option<u64>, NotificationError>) + 'static,
    ) -> Result<(), NotificationError>;

    pub async fn permission(&self) -> Result<NotificationPermission, NotificationError>;
    pub async fn request_permission(&self) -> Result<NotificationPermission, NotificationError>;
    pub async fn post(
        &self,
        id: NotificationId,
        content: NotificationContent,
    ) -> Result<(), NotificationError>;
    pub async fn withdraw(&self, id: NotificationId) -> Result<(), NotificationError>;
    pub fn on_open(
        &self,
        ctx: &SetupContext,
        handler: impl FnMut(NotificationId) + 'static,
    ) -> Result<(), NotificationError>;
}
```

Create an ID with `NotificationId::new(value)`. Kale encodes the app-local `u64` as 16 lowercase hexadecimal characters. The same ID identifies the notification to replace, withdraw and open. The mail app persists a mapping from a random ID to an account and mailbox before posting. On open it resolves the ID against current account state, checks access and navigates. An expired ID can open the inbox. Treat every incoming ID as untrusted, including IDs from the Android launcher.

## Binding a mailbox

Register the binding once under the app state root after restoring the mailbox and its last successfully submitted revision. The [demo](../examples/notifications-demo/src/lib.rs) initializes its state on first view setup so it can access the Android files directory. A revision identifies a new reason to notify. The app advances it when new mail arrives, even if the unread count stays the same. Keep the revision stable across restarts.

```rust
let notifications = use_notifications(ctx).expect("native app runner");
notifications.bind(
    ctx,
    mailbox_id,
    move || {
        let mailbox = mailbox.read();
        (mailbox.unread > 0).then(|| NotificationContent {
            revision: mailbox.arrival_revision,
            title: "New mail".into(),
            body: "Open your inbox to read it.".into(),
        })
    },
    last_submitted,
    move |result| match result {
        Ok(Some(revision)) => save_submitted_revision(revision),
        Ok(None) => {} // Withdrawn
        Err(error) => report_notification_error(error),
    },
)?;
```

* **First read.** Post a revision newer than the saved one. Skip an already submitted revision, even if the user dismissed it. An initial `None` withdraws any notification left by a previous run. Wait for the first real mailbox snapshot before binding so a loading placeholder cannot clear a valid notification.
* **Updates.** A tracked effect compares revisions before queueing work. A new revision posts or replaces under the same ID. Repeated reads of the same revision do nothing. A transition to `None` withdraws the notification and retains the last submitted revision. A later `Some` needs a new revision to alert again.
* **Completion.** Serialize native work per ID and coalesce pending changes to the latest desired state. Report `Ok(Some(revision))` after submission, `Ok(None)` after withdrawal and an error on failure. If a post finishes after the signal clears, follow it with withdrawal. A crash between native submission and saving the revision can cause a repeat on restart.
* **Ownership.** Allow one binding per ID. Component cleanup stops tracking and releases the binding. Use `None` to withdraw before removing a mailbox. Keep the binding above reconnectable views so rotation and scene changes cannot repost. Reserve direct `post` and `withdraw` for unbound IDs.

The example uses generic text because the unread count can change without a new arrival. A revision is a reason to alert. A change to the text alone does not refresh a visible notification.

* **Permission.** Distinguish `NotDetermined`, `Granted`, `Denied` and `Unknown`. Ask explicitly from a user action with a live host. Never prompt during setup or posting. Where there is no prompt, return the current status. Recheck on demand because settings can change outside the app.
* **Submission.** Await native submission where the API provides completion. Success means the request was submitted. The OS decides whether to display it. Return typed errors for known blocks, missing host configuration, unavailable services and native failures. Allow posting with unknown permission. A missing notification is a successful withdrawal.
* **Foreground.** The app decides which arrivals warrant an alert. Opening a window or changing focus alone should never create a new revision. A tap is the only event that triggers navigation.

## Delivering a tap

Install the native receiver before the platform can deliver a launch event. Queue owned IDs in arrival order until the app registers its handler. A single last-value signal would lose a burst of taps and could replay an old tap when a view reconnects.

1. Convert native arguments to a validated ID at the boundary. Copy only owned data across threads. Acknowledge native completion promptly after enqueueing.
2. Wake the existing platform loop. Drain on the UI thread after setup, outside native callbacks and layout. Pop one ID at a time and release queue borrows before invoking app code. If the handler disappears, leave the rest queued.
3. Register one handler in `setup_state` with [the two-tier app root](manual/05-app/app-lifecycle.md), or in the root setup of a single-root app. Remove it on component cleanup. The handler updates durable navigation state. A later scene or activity reads that state when it mounts.

Use a process-local FIFO. The OS supplies the cold-start event. The app persists its routing data. This gives one dispatch per accepted event within a running process, with no crash-recovery guarantee. Consume each native launch event once at its source. Two genuine taps on the same ID are distinct events.

## Native integration

| Backend | Posting and withdrawal | Activation and setup |
| --- | --- | --- |
| iOS and AppKit | Share a UserNotifications adapter. Query settings, request alerts explicitly and submit a `UNNotificationRequest` with a nil trigger. Withdraw pending and delivered entries by identifier. Check replacement of already delivered entries on both systems. | Retain the notification center delegate before launch finishes. On iOS, inspect `UIScene.ConnectionOptions.notificationResponse` in `KaleSceneDelegate` as well as delegate responses. Test which paths fire together and consume a launch response only once. Use the bundled macOS app from `cargo kale run`. [Delegate](https://developer.apple.com/documentation/usernotifications/unusernotificationcenter/delegate) · [Scene response](https://developer.apple.com/documentation/uikit/uiscene/connectionoptions/notificationresponse) · [Request ID](https://developer.apple.com/documentation/usernotifications/unnotificationrequest/identifier) |
| Android | Use `NotificationCompat` and a stable, app-named channel on API 26+. Use the ID as the tag with a fixed integer for both notify and cancel. Declare `android.permission.POST_NOTIFICATIONS` in `[package.metadata.kale.android]` or the app manifest. Supply a `kale_notification` drawable for the small icon, or use the default system icon. Request `POST_NOTIFICATIONS` on API 33+ and check app and channel settings. | Send an explicit immutable activity `PendingIntent` with a distinct data URI per ID. Extras alone cannot distinguish two intents. Handle the initial intent and `onNewIntent` in `KaleActivity`, consume the launch data before recreation and test task reuse. [Notifications](https://developer.android.com/develop/ui/views/notifications/build-notification) · [Channels](https://developer.android.com/develop/ui/views/notifications/channels) · [Permission](https://developer.android.com/develop/ui/views/notifications/notification-permission) · [PendingIntent](https://developer.android.com/reference/android/app/PendingIntent) |
| GTK on Linux | Use the existing `gio::Application` with `GNotification`, `send_notification` and `withdraw_notification`. Use a stable application ID and matching installed desktop file with D-Bus activation. | Register a string-parameter app action at startup, before `activate`. The action queues the ID and activates the app if needed. The current GTK root runs setup only on first activation, so test presenting an existing window too. [GIO](https://docs.gtk.org/gio/method.Application.send_notification.html) · [GNOME integration](https://developer.gnome.org/documentation/tutorials/notifications.html) |
| WinUI | Use Windows App SDK `AppNotificationManager`. Set the tag to the ID and remove by tag before replacing. The first use registers the unpackaged app with Windows. Install the full Windows App Runtime, including the [Singleton package](https://learn.microsoft.com/en-us/windows/windows-app-sdk/api/winrt/microsoft.windows.appnotifications.appnotificationmanager.register). The [bindings](../ui-core/src/winui/notifications_bindings.rs) use the Windows App SDK 1.7 metadata. | Subscribe to `NotificationInvoked` before `Register`, carry the ID in activation arguments and marshal to the dispatcher. Test cold launch and delivery to a running instance. Unregister on shutdown. [Registration](https://learn.microsoft.com/en-us/windows/windows-app-sdk/api/winrt/microsoft.windows.appnotifications.appnotificationmanager.register) · [Activation](https://learn.microsoft.com/en-us/windows/apps/develop/notifications/app-notifications/app-notifications-dotnet) |

## Try the demo

Run `cargo kale run -p notifications-demo` on desktop or add `--target ios` or `--target android` on mobile. Use the bundled app on macOS. For GTK use `cargo kale run -p notifications-demo` on Linux so the application ID matches the desktop file.

1. Allow notifications where prompted. Press **New mail** in both mailboxes. A second arrival in one mailbox should replace its notification while leaving the other one intact.
2. Tap a notification and check the opened mailbox. Repeat after exiting the app. For a cold launch on Linux, install a matching D-Bus-activatable desktop entry and service first.
3. Dismiss a notification, reconnect the host and restart. The same saved revision should stay dismissed. Press **New mail** to send a new revision. **Mark read** withdraws the notification.

The demo stores its last successful revision and unread state per mailbox. The app-level tap handler accepts only the two demo IDs. For multi-window apps, choose the destination in app state. The service currently has one handler per app.

The [shared tests](../ui-core/src/notifications/tests.rs) exercise an in-flight post followed by withdrawal, failed submission, saved revisions and taps queued before handler registration. The service covers immediate local notifications with a single default action.
