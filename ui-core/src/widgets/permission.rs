//! Component-scoped access to native privacy prompts.
use futures::channel::oneshot;
use kale_core::{SetupContext, StoredSignal};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Weak};

/// A capability an app can ask the user to grant.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
#[non_exhaustive]
pub enum Permission {
    Camera,
    Microphone,
}

/// Current authorization. A grant can expire or be revoked.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PermissionStatus {
    Granted,
    /// Access is absent. The system may or may not offer a prompt.
    NotGranted,
    /// The system explicitly reports a restriction, such as parental controls.
    Restricted,
}

#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum PermissionError {
    Unsupported,
    HostUnavailable,
    MissingDeclaration,
    Busy,
    Disposed,
    Native(String),
}

impl std::fmt::Display for PermissionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Unsupported => "This platform does not support permission requests",
            Self::HostUnavailable => "Permission requests need a live native host",
            Self::MissingDeclaration => "The app is missing a permission declaration",
            Self::Busy => "A permission request is already pending",
            Self::Disposed => "The permission handle's component was disposed",
            Self::Native(message) => message,
        })
    }
}

impl std::error::Error for PermissionError {}

pub type PermissionResult = Result<PermissionStatus, PermissionError>;

/// Optional platform capability for shared components.
pub trait PermissionPlatform {
    fn permission(ctx: &SetupContext, permission: Permission) -> PermissionHandle;
}

/// Native platforms can distinguish a promptable state from a final denial
/// even when both have the same public status.
#[cfg_attr(
    not(any(
        test,
        feature = "test-utils",
        feature = "appkit",
        feature = "uikit",
        feature = "android"
    )),
    allow(dead_code)
)]
pub(crate) enum Access {
    Promptable,
    Decided(PermissionStatus),
}

pub(crate) type Completion = Box<dyn FnOnce() + Send>;
pub(crate) type Slot = Rc<RefCell<Weak<()>>>;

pub(crate) struct Backend {
    pub slot: Slot,
    pub check: Box<dyn Fn() -> Result<Access, PermissionError>>,
    pub launch: Box<dyn Fn(Completion) -> Result<(), PermissionError>>,
    #[cfg(all(feature = "android", target_os = "android"))]
    pub rationale: Box<dyn Fn() -> Result<bool, PermissionError>>,
}

type Callback = Box<dyn FnOnce(PermissionResult)>;

struct Pending {
    done: oneshot::Receiver<()>,
    callback: Callback,
    reservation: Arc<()>,
}

struct State {
    backend: RefCell<Option<Rc<Backend>>>,
    pending: RefCell<Option<Pending>>,
    start: StoredSignal<()>,
}

/// A UI-thread handle shared by its clones. Disposal drops the app callback
/// even if the native prompt is still open.
#[derive(Clone)]
pub struct PermissionHandle(Rc<State>);

impl PermissionHandle {
    pub(crate) fn new(ctx: &SetupContext, backend: Backend) -> Self {
        let state = Rc::new(State {
            backend: RefCell::new(Some(Rc::new(backend))),
            pending: RefCell::new(None),
            start: ctx.create_signal(()),
        });
        ctx.on_cleanup({
            let state = state.clone();
            move || {
                state.backend.take();
                state.pending.take();
            }
        });

        // A request starts a fresh resource on the next tick. Only the
        // oneshot sender crosses threads. Recheck on the UI thread, including
        // when the native API reports an immediate result.
        let handle = Self(state);
        ctx.create_resource(handle.0.start.clone(), {
            let handle = handle.clone();
            move |()| {
                let pending = handle.0.pending.take();
                let handle = handle.clone();
                async move {
                    if let Some(pending) = pending {
                        let result = match pending.done.await {
                            Ok(()) => handle.check(),
                            Err(_) => Err(PermissionError::HostUnavailable),
                        };
                        drop(pending.reservation);
                        if handle.0.backend.borrow().is_some() {
                            (pending.callback)(result);
                        }
                    }
                }
            }
        });
        handle
    }

    /// Read current authorization without presenting UI.
    pub fn check(&self) -> PermissionResult {
        let backend = self
            .0
            .backend
            .borrow()
            .clone()
            .ok_or(PermissionError::Disposed)?;
        match (backend.check)()? {
            Access::Promptable => Ok(PermissionStatus::NotGranted),
            Access::Decided(status) => Ok(status),
        }
    }

    #[cfg(all(feature = "android", target_os = "android"))]
    pub(crate) fn should_show_rationale(&self) -> Result<bool, PermissionError> {
        let backend = self
            .0
            .backend
            .borrow()
            .clone()
            .ok_or(PermissionError::Disposed)?;
        (backend.rationale)()
    }

    /// Ask from a user action. An accepted request completes once on a later
    /// UI turn while the component is live. Launch errors return immediately
    /// without a callback. A host accepts only one outstanding request.
    pub fn request(
        &self,
        complete: impl FnOnce(PermissionResult) + 'static,
    ) -> Result<(), PermissionError> {
        let backend = self
            .0
            .backend
            .borrow()
            .clone()
            .ok_or(PermissionError::Disposed)?;
        if backend.slot.borrow().upgrade().is_some() {
            return Err(PermissionError::Busy);
        }
        let access = (backend.check)()?;
        let reservation = Arc::new(());
        backend.slot.replace(Arc::downgrade(&reservation));
        let (sender, done) = oneshot::channel();
        // Keep the host busy until both the native request and the UI
        // delivery have finished, even if the component is disposed.
        let native = reservation.clone();
        let finish = move || {
            drop(native);
            let _ = sender.send(());
        };
        match access {
            Access::Promptable => (backend.launch)(Box::new(finish))?,
            Access::Decided(_) => finish(),
        }
        // If cleanup ran synchronously during launch, drop the callback while
        // `native` keeps the host slot reserved until completion.
        if self.0.backend.borrow().is_none() {
            return Ok(());
        }
        self.0.pending.replace(Some(Pending {
            done,
            callback: Box::new(complete),
            reservation,
        }));
        self.0.start.update(());
        Ok(())
    }
}

#[cfg(any(feature = "gtk", feature = "winui"))]
fn unsupported(ctx: &SetupContext) -> PermissionHandle {
    PermissionHandle::new(
        ctx,
        Backend {
            slot: Slot::default(),
            check: Box::new(|| Err(PermissionError::Unsupported)),
            launch: Box::new(|_| Err(PermissionError::Unsupported)),
        },
    )
}

#[cfg(feature = "gtk")]
impl PermissionPlatform for crate::gtk::platform::Gtk {
    fn permission(ctx: &SetupContext, _: Permission) -> PermissionHandle {
        unsupported(ctx)
    }
}

#[cfg(feature = "winui")]
impl PermissionPlatform for crate::winui::platform::WinUI {
    fn permission(ctx: &SetupContext, _: Permission) -> PermissionHandle {
        unsupported(ctx)
    }
}

#[cfg(test)]
mod tests;
