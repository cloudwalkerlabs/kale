use super::Platform;
use speck_core::{Component, ContextKey, ReadStoredSignal, SetupContext, Signal, StoredSignal};
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::marker::PhantomData;
use std::rc::Rc;
use std::time::Duration;

/// Display duration for a [`Toast`].
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ToastDuration {
    /// Short transient feedback (2 seconds).
    #[default]
    Short,
    /// Longer feedback, suitable when an action is offered (4 seconds).
    Long,
    /// Explicit duration before auto-dismissing.
    Custom(Duration),
}

impl ToastDuration {
    pub fn as_duration(self) -> Duration {
        match self {
            ToastDuration::Short => Duration::from_secs(2),
            ToastDuration::Long => Duration::from_secs(4),
            ToastDuration::Custom(duration) => duration,
        }
    }
}

/// Optional action button displayed inside a [`Toast`] (snackbar style).
#[derive(Clone)]
pub struct ToastAction {
    pub label: String,
    pub on_press: Rc<dyn Fn()>,
}

/// A transient message (toast or snackbar) displayed near the bottom of the window.
#[derive(Clone)]
pub struct Toast {
    pub message: String,
    pub duration: ToastDuration,
    pub action: Option<ToastAction>,
    pub on_dismiss: Option<Rc<dyn Fn()>>,
}

impl Toast {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            duration: ToastDuration::default(),
            action: None,
            on_dismiss: None,
        }
    }

    pub fn duration(mut self, duration: ToastDuration) -> Self {
        self.duration = duration;
        self
    }

    /// Adds an optional action button (snackbar style).
    pub fn action(mut self, label: impl Into<String>, on_press: impl Fn() + 'static) -> Self {
        self.action = Some(ToastAction {
            label: label.into(),
            on_press: Rc::new(on_press),
        });
        self
    }

    /// Registers a callback invoked when the toast is dismissed (either by
    /// timeout, user action, or programmatic dismissal).
    pub fn on_dismiss(mut self, on_dismiss: impl Fn() + 'static) -> Self {
        self.on_dismiss = Some(Rc::new(on_dismiss));
        self
    }
}

/// An active toast paired with a monotonic identifier so re-showing identical
/// text is always treated as a fresh presentation.
#[derive(Clone)]
pub struct ActiveToast {
    pub id: u64,
    pub toast: Toast,
}

/// Context key for the nearest [`ToastController`].
pub static TOAST: ContextKey<ToastController> = ContextKey::new();

/// Returns the nearest [`ToastController`] in context, if one has been provided.
pub fn use_toast(ctx: &SetupContext) -> Option<ToastController> {
    ctx.use_context(&TOAST).map(|s| s.read())
}

/// Creates a [`ToastController`], provides it via [`TOAST`] on `ctx`, and returns it.
pub fn provide_toast(ctx: &SetupContext) -> ToastController {
    let controller = ToastController::new(ctx);
    ctx.provide_context(&TOAST, controller.clone());
    controller
}

/// Reactive controller backing a [`ToastHost`].
///
/// Cheap to clone. Calling [`show`](Self::show) presents immediately when idle
/// or enqueues behind the active toast; [`replace`](Self::replace) swaps the
/// active toast immediately.
#[derive(Clone)]
pub struct ToastController {
    current: StoredSignal<Option<ActiveToast>>,
    queue: Rc<RefCell<VecDeque<ActiveToast>>>,
    next_id: Rc<Cell<u64>>,
}

impl ToastController {
    pub fn new(ctx: &SetupContext) -> Self {
        Self {
            current: ctx.create_signal(None),
            queue: Rc::new(RefCell::new(VecDeque::new())),
            next_id: Rc::new(Cell::new(1)),
        }
    }

    fn alloc_id(&self) -> u64 {
        let id = self.next_id.get();
        self.next_id.set(id.wrapping_add(1).max(1));
        id
    }

    /// Returns a read-only handle to the currently active toast.
    pub fn current(&self) -> ReadStoredSignal<Option<ActiveToast>> {
        self.current.clone().read_only()
    }

    /// Returns the number of queued toasts waiting behind the active one.
    pub fn queued_len(&self) -> usize {
        self.queue.borrow().len()
    }

    /// Shows `toast` immediately if nothing is active, otherwise enqueues it.
    pub fn show(&self, toast: Toast) -> u64 {
        let active = ActiveToast {
            id: self.alloc_id(),
            toast,
        };
        let id = active.id;
        if self.current.read().is_none() {
            self.current.update(Some(active));
        } else {
            self.queue.borrow_mut().push_back(active);
        }
        id
    }

    /// Immediately replaces the active toast with `toast`.
    ///
    /// If an active toast was showing, its `on_dismiss` callback is invoked.
    /// Any previously queued toasts remain queued behind the replacement.
    pub fn replace(&self, toast: Toast) -> u64 {
        let previous = self.current.read();
        let active = ActiveToast {
            id: self.alloc_id(),
            toast,
        };
        let id = active.id;
        self.current.update(Some(active));
        if let Some(prev) = previous
            && let Some(on_dismiss) = prev.toast.on_dismiss
        {
            on_dismiss();
        }
        id
    }

    /// Dismisses the currently active toast (if any) and advances the queue.
    pub fn dismiss(&self) {
        let active_id = self.current.read().map(|a| a.id);
        if let Some(id) = active_id {
            self.complete(id);
        }
    }

    /// Dismisses the active toast only if its id matches `id`.
    ///
    /// Safe to call from stale auto-dismiss timers or action handlers.
    pub fn dismiss_id(&self, id: u64) {
        self.complete(id);
    }

    /// Clears all queued toasts and dismisses the currently active toast.
    pub fn clear(&self) {
        self.queue.borrow_mut().clear();
        self.dismiss();
    }

    /// Called by a [`ToastPlatform`] backend when the toast with `id` finishes
    /// (timer expired, action pressed, or dismissed). No-op if `id` is no longer
    /// the active toast.
    pub fn complete(&self, id: u64) {
        let Some(current) = self.current.read() else {
            return;
        };
        if current.id != id {
            return;
        }
        let next = self.queue.borrow_mut().pop_front();
        self.current.update(next);
        if let Some(on_dismiss) = current.toast.on_dismiss {
            on_dismiss();
        }
    }

    /// Handles a user press on the active toast's action button.
    ///
    /// Dismisses the toast first so the action callback can immediately
    /// enqueue or display a follow-up toast without it being dropped.
    pub fn trigger_action(&self, id: u64) {
        let Some(current) = self.current.read() else {
            return;
        };
        if current.id != id {
            return;
        }
        let action = current.toast.action.clone();
        self.complete(id);
        if let Some(action) = action {
            (action.on_press)();
        }
    }
}

/// Declarative host component that renders toasts from a [`ToastController`]
/// using the platform's [`ToastPlatform`] implementation.
pub struct ToastHost<P> {
    pub(crate) controller: ToastController,
    platform: PhantomData<P>,
}

impl<P> ToastHost<P> {
    pub fn new(controller: ToastController) -> Self {
        Self {
            controller,
            platform: PhantomData,
        }
    }

    pub fn controller(&self) -> &ToastController {
        &self.controller
    }
}

/// Native host implementation for [`ToastHost`].
pub trait ToastPlatform: Platform {
    fn mount_toast_host(ctx: &mut SetupContext, host: ToastHost<Self>)
    where
        Self: Sized;
}

impl<P: ToastPlatform> Component for ToastHost<P> {
    fn setup(self: Box<Self>, ctx: &mut SetupContext) {
        P::mount_toast_host(ctx, *self);
    }
}
