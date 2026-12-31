//! App-scoped local notifications. Bind a signal in the app state root and
//! handle taps there so that recreating a host never replays an alert.
use futures::StreamExt;
use futures::channel::mpsc;
use futures::future::LocalBoxFuture;
use kale_core::{ContextKey, SetupContext, Signal};
use std::cell::{Cell, RefCell};
use std::collections::{HashSet, VecDeque};
use std::rc::Rc;

static NOTIFICATIONS: ContextKey<Notifications> = ContextKey::new();

/// Returns the service installed by the native app runner or by
/// `TestHarness::with_notifications`. Embedded views without an app runner
/// and `TestHarness::new` return `None`.
pub fn use_notifications(ctx: &SetupContext) -> Option<Notifications> {
    let service = ctx.use_context(&NOTIFICATIONS)?.read();
    service.0.backend.start();
    Some(service)
}

/// Stable app-local identity. The fixed-width encoding fits native tags and
/// round-trips through launch arguments without escaping.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct NotificationId(u64);

impl NotificationId {
    pub const fn new(value: u64) -> Self {
        Self(value)
    }

    pub fn value(self) -> u64 {
        self.0
    }

    fn parse(text: &str) -> Option<Self> {
        if text.len() != 16
            || !text
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return None;
        }
        u64::from_str_radix(text, 16).ok().map(Self)
    }
}

impl std::fmt::Display for NotificationId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:016x}", self.0)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotificationContent {
    /// Increase for each new alert. Changing only the text never re-alerts.
    pub revision: u64,
    pub title: String,
    pub body: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NotificationPermission {
    NotDetermined,
    Granted,
    Denied,
    Unknown,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum NotificationError {
    Denied,
    Unavailable,
    AlreadyBound,
    HandlerAlreadyRegistered,
    Native(String),
}

impl std::fmt::Display for NotificationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Denied => f.write_str("Notifications are disabled"),
            Self::Unavailable => f.write_str("Notifications are unavailable"),
            Self::AlreadyBound => f.write_str("This notification already has a binding"),
            Self::HandlerAlreadyRegistered => {
                f.write_str("A notification handler is already registered")
            }
            Self::Native(error) => f.write_str(error),
        }
    }
}

impl std::error::Error for NotificationError {}

pub(crate) type Task<T> = LocalBoxFuture<'static, Result<T, NotificationError>>;

pub(crate) trait Backend {
    fn start(&self) {}
    fn permission(&self, request: bool) -> Task<NotificationPermission>;
    fn post(&self, id: NotificationId, content: NotificationContent) -> Task<()>;
    fn withdraw(&self, id: NotificationId) -> Task<()>;
}

type Handler = Rc<RefCell<dyn FnMut(NotificationId)>>;

#[derive(Clone)]
pub(crate) struct OpenSender(mpsc::UnboundedSender<Option<NotificationId>>);

impl OpenSender {
    pub fn open(&self, argument: &str) -> bool {
        if let Some(id) = NotificationId::parse(argument) {
            return self.send(id);
        }
        false
    }

    pub(crate) fn send(&self, id: NotificationId) -> bool {
        self.0.unbounded_send(Some(id)).is_ok()
    }
}

/// Native callbacks may arrive on other threads or before the app root exists.
pub(crate) struct OpenEvents {
    pub sender: OpenSender,
    receiver: mpsc::UnboundedReceiver<Option<NotificationId>>,
}

impl OpenEvents {
    pub fn new() -> Self {
        let (sender, receiver) = mpsc::unbounded();
        Self {
            sender: OpenSender(sender),
            receiver,
        }
    }
}

struct State {
    backend: Box<dyn Backend>,
    sender: OpenSender,
    handler: RefCell<Option<Handler>>,
    bindings: RefCell<HashSet<NotificationId>>,
}

#[derive(Clone)]
pub struct Notifications(Rc<State>);

impl Notifications {
    pub(crate) fn install(ctx: &SetupContext, backend: impl Backend + 'static, events: OpenEvents) {
        let state = Rc::new(State {
            backend: Box::new(backend),
            sender: events.sender,
            handler: RefCell::new(None),
            bindings: RefCell::new(HashSet::new()),
        });
        ctx.set_static_context(&NOTIFICATIONS, Self(state.clone()));
        let mut receiver = Some(events.receiver);
        ctx.create_resource((), move |()| {
            let mut receiver = receiver.take().unwrap();
            let state = state.clone();
            async move {
                let mut pending = VecDeque::new();
                while let Some(event) = receiver.next().await {
                    pending.extend(event);
                    loop {
                        let Some(handler) = state.handler.borrow().clone() else {
                            break;
                        };
                        let Some(id) = pending.pop_front() else { break };
                        handler.borrow_mut()(id);
                    }
                }
            }
        });
    }

    /// Deliver each tap once on the UI thread, including taps queued before setup.
    pub fn on_open(
        &self,
        ctx: &SetupContext,
        handler: impl FnMut(NotificationId) + 'static,
    ) -> Result<(), NotificationError> {
        if self.0.handler.borrow().is_some() {
            return Err(NotificationError::HandlerAlreadyRegistered);
        }
        self.0.handler.replace(Some(Rc::new(RefCell::new(handler))));
        ctx.on_cleanup({
            let state = self.0.clone();
            move || {
                state.handler.take();
            }
        });
        // Wake the receiver even when no new tap arrives.
        let _ = self.0.sender.0.unbounded_send(None);
        Ok(())
    }

    pub async fn permission(&self) -> Result<NotificationPermission, NotificationError> {
        self.0.backend.permission(false).await
    }

    /// Call from a user action with a live host. Binding never requests permission.
    /// WinUI reads the current setting. GTK returns [`NotificationPermission::Unknown`].
    /// Neither backend prompts.
    pub async fn request_permission(&self) -> Result<NotificationPermission, NotificationError> {
        self.0.backend.permission(true).await
    }

    /// Submit an unbound notification. Completion reports submission, not display.
    pub async fn post(
        &self,
        id: NotificationId,
        content: NotificationContent,
    ) -> Result<(), NotificationError> {
        if self.0.bindings.borrow().contains(&id) {
            return Err(NotificationError::AlreadyBound);
        }
        self.0.backend.post(id, content).await
    }

    pub async fn withdraw(&self, id: NotificationId) -> Result<(), NotificationError> {
        if self.0.bindings.borrow().contains(&id) {
            return Err(NotificationError::AlreadyBound);
        }
        self.0.backend.withdraw(id).await
    }

    /// Track one notification for the lifetime of this component. Restore
    /// `last_submitted` from app storage and save each successful `Some(revision)`
    /// reported by `on_result`. `None` withdraws without resetting the revision.
    /// Disposing the component stops tracking and leaves the notification alone.
    /// Only a revision newer than the last successful submission triggers a
    /// post. Changing the text alone never updates a bound notification.
    pub fn bind(
        &self,
        ctx: &SetupContext,
        id: NotificationId,
        desired: impl Signal<Value = Option<NotificationContent>> + 'static,
        last_submitted: Option<u64>,
        on_result: impl FnMut(Result<Option<u64>, NotificationError>) + 'static,
    ) -> Result<(), NotificationError> {
        if !self.0.bindings.borrow_mut().insert(id) {
            return Err(NotificationError::AlreadyBound);
        }
        let active = Rc::new(Cell::new(true));
        let state = self.0.clone();
        ctx.on_cleanup({
            let active = active.clone();
            move || {
                active.set(false);
                state.bindings.borrow_mut().remove(&id);
            }
        });

        // The effect only queues changes. Restarting a resource on every read
        // would cancel a native operation that might still complete later.
        let (sender, receiver) = mpsc::unbounded();
        ctx.create_effect(move |_, previous: Option<Option<u64>>| {
            let next = desired.read();
            let revision = next.as_ref().map(|content| content.revision);
            if previous != Some(revision) {
                let _ = sender.unbounded_send(next);
            }
            revision
        });
        let state = self.0.clone();
        let mut worker = Some((receiver, on_result));
        ctx.create_resource((), move |()| {
            let (mut receiver, mut on_result) = worker.take().unwrap();
            let state = state.clone();
            let active = active.clone();
            async move {
                let mut submitted = last_submitted;
                while active.get() {
                    let Some(mut next) = receiver.next().await else {
                        break;
                    };
                    if !active.get() {
                        break;
                    }
                    while let Ok(latest) = receiver.try_recv() {
                        next = latest;
                    }
                    let result = match next {
                        Some(content) => {
                            let revision = content.revision;
                            if submitted.is_some_and(|last| revision <= last) {
                                continue;
                            }
                            state.backend.post(id, content).await.map(|()| {
                                submitted = Some(revision);
                                Some(revision)
                            })
                        }
                        None => state.backend.withdraw(id).await.map(|()| None),
                    };
                    if !active.get() {
                        break;
                    }
                    on_result(result);
                }
            }
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests;
