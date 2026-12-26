use kale::prelude::*;
use std::cell::OnceCell;
use std::path::PathBuf;
use std::rc::Rc;

kale::app!(state = setup_state, view = setup_view);

#[derive(Clone)]
struct Mailbox {
    name: &'static str,
    revision: StoredSignal<u64>,
    desired: StoredSignal<Option<NotificationContent>>,
    status: StoredSignal<String>,
}

#[derive(Clone)]
struct Demo {
    mailboxes: [Mailbox; 2],
    opened: StoredSignal<String>,
    request: StoredSignal<bool>,
    permission: ReadStoredSignal<ResourceState<String>>,
}

// Android supplies its files directory with the first activity. Initialize
// the bindings there, but own them under the process root across rotations.
struct App {
    root: SetupContext,
    demo: OnceCell<Demo>,
}

static APP: kale::core::ContextKey<Rc<App>> = kale::core::ContextKey::new();

fn setup_state(ctx: &mut SetupContext) {
    ctx.set_static_context(
        &APP,
        Rc::new(App {
            root: ctx.new_child(),
            demo: OnceCell::new(),
        }),
    );
}

fn create_demo(ctx: &SetupContext, directory: Option<PathBuf>) -> Demo {
    let notifications = use_notifications(ctx).expect("native app runner");
    let opened = ctx.create_signal("Tap a notification to open its mailbox.".to_string());
    let request = ctx.create_signal(false);
    let permission = ctx.create_resource(request.clone(), {
        let notifications = notifications.clone();
        move |request| {
            let notifications = notifications.clone();
            async move {
                let result = if request {
                    notifications.request_permission().await
                } else {
                    notifications.permission().await
                };
                match result {
                    Ok(NotificationPermission::Granted) => "Notifications enabled".into(),
                    Ok(NotificationPermission::NotDetermined) => {
                        "Allow notifications to try the demo.".into()
                    }
                    Ok(NotificationPermission::Denied) => {
                        "Notifications disabled in system settings".into()
                    }
                    Ok(NotificationPermission::Unknown) => {
                        "Your desktop controls notification delivery.".into()
                    }
                    Err(error) => error.to_string(),
                }
            }
        }
    });
    let mailboxes = ["Personal", "Work"].map(|name| {
        let id = NotificationId::new(if name == "Personal" { 1 } else { 2 });
        let path = directory.as_ref().map(|dir| dir.join(name));
        let saved = path
            .as_ref()
            .and_then(|path| std::fs::read_to_string(path).ok());
        let revision = saved
            .as_deref()
            .and_then(|text| text.trim().parse::<u64>().ok())
            .unwrap_or_default();
        let unread = saved.as_ref().is_some_and(|text| text.starts_with('+'));
        let desired = ctx.create_signal(unread.then(|| message(name, revision)));
        let status = ctx.create_signal(if unread {
            format!("Message {revision} · Previously submitted")
        } else {
            "No unread messages".to_string()
        });
        notifications
            .bind(ctx, id, desired.clone(), Some(revision), {
                let status = status.clone();
                let mut submitted = revision;
                move |result| {
                    if let Ok(posted) = result {
                        submitted = posted.unwrap_or(submitted);
                        if let Some(path) = &path {
                            let record = if posted.is_some() {
                                format!("+{submitted}")
                            } else {
                                submitted.to_string()
                            };
                            if let Err(error) = std::fs::write(path, record) {
                                status.update(format!("Could not save mailbox: {error}"));
                                return;
                            }
                        }
                    }
                    status.update(match result {
                        Ok(Some(revision)) => format!("Message {revision} · Notification sent"),
                        Ok(None) => "No unread messages".to_string(),
                        Err(error) => error.to_string(),
                    })
                }
            })
            .unwrap();
        Mailbox {
            name,
            revision: ctx.create_signal(revision),
            desired,
            status,
        }
    });
    notifications
        .on_open(ctx, {
            let opened = opened.clone();
            move |id| match id.value() {
                1 => opened.update("Opened Personal from a notification."),
                2 => opened.update("Opened Work from a notification."),
                _ => (),
            }
        })
        .unwrap();
    Demo {
        mailboxes,
        opened,
        request,
        permission,
    }
}

fn message(name: &str, revision: u64) -> NotificationContent {
    NotificationContent {
        revision,
        title: format!("New mail in {name}"),
        body: format!("Message {revision} · Tap to open {name}"),
    }
}

fn column(gap: usize) -> Flex {
    Flex::new(
        FlexProps {
            direction: FlexDirection::Column,
            gap: FlexUnit::Absolute(gap),
            ..Default::default()
        }
        .into_signal(),
    )
}

fn mailbox_view(mailbox: Mailbox) -> Flex {
    let Mailbox {
        name,
        revision,
        desired,
        status,
    } = mailbox;
    let clear = desired.clone();
    column(6)
        .with_child(move |_| {
            Label::new(name)
                .font_size(20.0)
                .font_weight(|| FontWeight::Semibold)
        })
        .with_child(move |_| Label::new(status))
        .with_child(move |_| {
            Flex::new(
                FlexProps {
                    gap: FlexUnit::Absolute(12),
                    ..Default::default()
                }
                .into_signal(),
            )
            .with_child(move |_| {
                Button::new("New mail", move || {
                    let next = revision.read() + 1;
                    revision.update(next);
                    desired.update(Some(message(name, next)));
                })
                .role(ButtonRole::Primary)
            })
            .with_child(move |_| Button::new("Mark read", move || clear.update(None)))
        })
}

fn setup_view(ctx: &mut SetupContext) {
    let app = ctx.use_context(&APP).unwrap().read();
    let Demo {
        mailboxes: [personal, work],
        opened,
        request,
        permission,
    } = app
        .demo
        .get_or_init(|| create_demo(&app.root, storage(ctx)))
        .clone();
    let contents = column(20)
        .modifier(Modifier::new().paddings(EdgeInsets::all(24)))
        .with_child(|_| {
            Label::new("Mail notifications")
                .font_size(27.0)
                .font_weight(|| FontWeight::Bold)
        })
        .with_child(move |_| {
            Label::new(move || match permission.read() {
                ResourceState::Loading(_) => "Checking notification settings…".to_string(),
                ResourceState::Ready(text) => text,
            })
        })
        .with_child(move |_| {
            Button::new("Allow notifications", move || request.update(true)).enabled(cfg!(any(
                target_os = "ios",
                target_os = "android",
                all(target_os = "macos", not(feature = "gtk"))
            )))
        })
        .with_child(move |_| mailbox_view(personal))
        .with_child(move |_| mailbox_view(work))
        .with_child(move |_| Label::new(opened));
    ctx.child(Window::new("Mail notifications", contents, 460.0, 480.0));
}

fn storage(ctx: &SetupContext) -> Option<PathBuf> {
    let directory = platform_directory(ctx)?.join("io.cloudwalkerlabs.kale.notificationsdemo");
    std::fs::create_dir_all(&directory).ok()?;
    Some(directory)
}

#[cfg(target_os = "android")]
fn platform_directory(ctx: &SetupContext) -> Option<PathBuf> {
    let activity = ctx.use_context(&kale::platform::android::ACTIVITY)?.read();
    let directory = activity.call_object("getNoBackupFilesDir", "()Ljava/io/File;", &[])?;
    directory
        .try_call_string("getAbsolutePath")
        .ok()?
        .map(PathBuf::from)
}

#[cfg(target_os = "ios")]
fn platform_directory(_: &SetupContext) -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("HOME")?).join("Library/Application Support"))
}

#[cfg(target_os = "macos")]
fn platform_directory(_: &SetupContext) -> Option<PathBuf> {
    Some(std::env::home_dir()?.join("Library/Application Support"))
}

#[cfg(target_os = "linux")]
fn platform_directory(_: &SetupContext) -> Option<PathBuf> {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| Some(std::env::home_dir()?.join(".local/share")))
}

#[cfg(target_os = "windows")]
fn platform_directory(_: &SetupContext) -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
}
