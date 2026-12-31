//! Pure back-handler dispatch table used by the Android backend's
//! `ActivityBack`. Kept target-independent so host `cargo test` can exercise
//! consumption, fallthrough, replacement, re-entrant replacement, component
//! cleanup, and activity-recreation lifecycles directly.

use std::cell::RefCell;
use std::rc::Rc;

pub(crate) type BackHandler = Box<dyn FnMut() -> bool>;
pub(crate) type ScopedBackHandler = Rc<dyn Fn() -> bool>;

#[derive(Default)]
pub(crate) struct BackDispatch {
    handler: RefCell<Option<BackHandler>>,
    modal_scoped: RefCell<Vec<ScopedBackHandler>>,
    scoped: RefCell<Vec<ScopedBackHandler>>,
}

impl BackDispatch {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn replace_handler(&self, handler: impl FnMut() -> bool + 'static) {
        self.handler.replace(Some(Box::new(handler)));
    }

    pub(crate) fn push_scoped(&self, handler: ScopedBackHandler) {
        self.scoped.borrow_mut().push(handler);
    }

    pub(crate) fn remove_scoped(&self, handler: &ScopedBackHandler) {
        self.scoped
            .borrow_mut()
            .retain(|registered| !Rc::ptr_eq(registered, handler));
    }

    pub(crate) fn push_modal_scoped(&self, handler: ScopedBackHandler) {
        self.modal_scoped.borrow_mut().push(handler);
    }

    pub(crate) fn remove_modal_scoped(&self, handler: &ScopedBackHandler) {
        self.modal_scoped
            .borrow_mut()
            .retain(|registered| !Rc::ptr_eq(registered, handler));
    }

    fn dispatch_scoped(handlers: &RefCell<Vec<ScopedBackHandler>>) -> bool {
        // A callback can mount or dispose components. Release the borrow before
        // calling it, and skip any handlers removed since the snapshot.
        let snapshot = handlers.borrow().clone();
        snapshot.iter().rev().any(|handler| {
            let registered = handlers
                .borrow()
                .iter()
                .any(|current| Rc::ptr_eq(current, handler));
            registered && handler()
        })
    }

    /// Dispatches a Back press in priority order:
    /// 1. Modal scoped handlers (LIFO, e.g. `NavigationDrawer`).
    /// 2. Scoped handlers (LIFO, e.g. `NavigationStack` or
    ///    `register_scoped_back_handler`).
    /// 3. The activity-level handler from `register_back_handler`.
    ///
    /// Returns `true` if any handler consumed the Back press, or `false` to
    /// allow native Android dispatch to proceed.
    pub(crate) fn dispatch(&self) -> bool {
        if Self::dispatch_scoped(&self.modal_scoped) || Self::dispatch_scoped(&self.scoped) {
            return true;
        }
        let Some(mut handler) = self.handler.take() else {
            return false;
        };
        let handled = handler();
        // A running callback can replace itself. Keep that replacement.
        if self.handler.borrow().is_none() {
            self.handler.replace(Some(handler));
        }
        handled
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn empty_dispatch_falls_through_to_native() {
        let dispatch = BackDispatch::new();
        assert!(!dispatch.dispatch());
    }

    #[test]
    fn handler_true_consumes_and_false_falls_through() {
        let dispatch = BackDispatch::new();
        let consume = Rc::new(Cell::new(true));
        let calls = Rc::new(Cell::new(0usize));

        let consume_cb = consume.clone();
        let calls_cb = calls.clone();
        dispatch.replace_handler(move || {
            calls_cb.set(calls_cb.get() + 1);
            consume_cb.get()
        });

        assert!(dispatch.dispatch());
        assert_eq!(calls.get(), 1);

        consume.set(false);
        assert!(!dispatch.dispatch());
        assert_eq!(calls.get(), 2);
    }

    #[test]
    fn replacing_handler_drops_previous_and_invokes_new() {
        struct DropFlag(Rc<Cell<bool>>);
        impl Drop for DropFlag {
            fn drop(&mut self) {
                self.0.set(true);
            }
        }

        let dispatch = BackDispatch::new();
        let dropped = Rc::new(Cell::new(false));
        let first_calls = Rc::new(Cell::new(0usize));
        let second_calls = Rc::new(Cell::new(0usize));

        let flag = DropFlag(dropped.clone());
        let first_cb = first_calls.clone();
        dispatch.replace_handler(move || {
            let _keep = &flag;
            first_cb.set(first_cb.get() + 1);
            true
        });

        assert!(dispatch.dispatch());
        assert_eq!(first_calls.get(), 1);
        assert!(!dropped.get());

        let second_cb = second_calls.clone();
        dispatch.replace_handler(move || {
            second_cb.set(second_cb.get() + 1);
            false
        });

        assert!(dropped.get(), "replaced handler should be dropped");
        assert!(!dispatch.dispatch());
        assert_eq!(first_calls.get(), 1);
        assert_eq!(second_calls.get(), 1);
    }

    #[test]
    fn reentrant_replacement_keeps_new_handler() {
        let dispatch = Rc::new(BackDispatch::new());
        let log = Rc::new(RefCell::new(Vec::<&'static str>::new()));

        let d = dispatch.clone();
        let l = log.clone();
        dispatch.replace_handler(move || {
            l.borrow_mut().push("first");
            let l2 = l.clone();
            d.replace_handler(move || {
                l2.borrow_mut().push("second");
                false
            });
            true
        });

        assert!(dispatch.dispatch());
        assert!(!dispatch.dispatch());
        assert_eq!(*log.borrow(), vec!["first", "second"]);
    }

    #[test]
    fn activity_recreation_drops_old_handler_and_starts_fresh() {
        struct DropFlag(Rc<Cell<bool>>);
        impl Drop for DropFlag {
            fn drop(&mut self) {
                self.0.set(true);
            }
        }

        let old_dropped = Rc::new(Cell::new(false));
        let old_activity = BackDispatch::new();
        let flag = DropFlag(old_dropped.clone());
        old_activity.replace_handler(move || {
            let _keep = &flag;
            true
        });
        assert!(old_activity.dispatch());

        // Activity destroyed during recreation.
        drop(old_activity);
        assert!(old_dropped.get());

        // Recreated activity starts with no inherited handler.
        let recreated = BackDispatch::new();
        assert!(!recreated.dispatch());

        recreated.replace_handler(|| true);
        assert!(recreated.dispatch());
    }

    #[test]
    fn scoped_dispatch_skips_handlers_disposed_by_a_newer_handler() {
        let dispatch = Rc::new(BackDispatch::new());
        let older: ScopedBackHandler = Rc::new(|| true);
        dispatch.push_scoped(older.clone());
        let weak = Rc::downgrade(&dispatch);
        dispatch.push_scoped(Rc::new(move || {
            weak.upgrade().unwrap().remove_scoped(&older);
            false
        }));

        assert!(!dispatch.dispatch());
    }

    #[test]
    fn modal_and_scoped_handlers_precede_activity_handler_in_lifo_order() {
        let dispatch = BackDispatch::new();
        let log = Rc::new(RefCell::new(Vec::<&'static str>::new()));

        let l = log.clone();
        dispatch.replace_handler(move || {
            l.borrow_mut().push("activity");
            true
        });

        let nav_active = Rc::new(Cell::new(true));
        let nav_handler: ScopedBackHandler = {
            let l = log.clone();
            let active = nav_active.clone();
            Rc::new(move || {
                l.borrow_mut().push("nav");
                active.get()
            })
        };
        dispatch.push_scoped(nav_handler.clone());

        let drawer_open = Rc::new(Cell::new(true));
        let modal_handler: ScopedBackHandler = {
            let l = log.clone();
            let open = drawer_open.clone();
            Rc::new(move || {
                l.borrow_mut().push("drawer");
                open.get()
            })
        };
        dispatch.push_modal_scoped(modal_handler.clone());

        // Drawer consumes first.
        assert!(dispatch.dispatch());
        assert_eq!(*log.borrow(), vec!["drawer"]);

        // Drawer closes; NavigationStack consumes next.
        log.borrow_mut().clear();
        drawer_open.set(false);
        assert!(dispatch.dispatch());
        assert_eq!(*log.borrow(), vec!["drawer", "nav"]);

        // NavigationStack at root; falls through to activity handler.
        log.borrow_mut().clear();
        nav_active.set(false);
        assert!(dispatch.dispatch());
        assert_eq!(*log.borrow(), vec!["drawer", "nav", "activity"]);

        // Removing scoped handlers on unmount leaves only the activity handler.
        log.borrow_mut().clear();
        dispatch.remove_modal_scoped(&modal_handler);
        dispatch.remove_scoped(&nav_handler);
        assert!(dispatch.dispatch());
        assert_eq!(*log.borrow(), vec!["activity"]);
    }
}
