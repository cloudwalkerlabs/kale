//! Pure back-handler dispatch table used by the Android backend's
//! `KaleActivity` and `mount_view` hosts. Kept target-independent so host
//! `cargo test` can exercise consumption, fallthrough, modal priority, nested
//! screens, replacement, re-entrant replacement, component cleanup, mount
//! isolation, disposal, remounting, and activity-recreation lifecycles
//! directly.

use kale_core::SetupContext;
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

    pub(crate) fn register_scoped(
        self: &Rc<Self>,
        ctx: &SetupContext,
        handler: impl Fn() -> bool + 'static,
    ) {
        let handler: ScopedBackHandler = Rc::new(handler);
        self.push_scoped(handler.clone());
        let dispatch = Rc::clone(self);
        ctx.on_cleanup(move || {
            dispatch.remove_scoped(&handler);
        });
    }

    pub(crate) fn register_modal_scoped(
        self: &Rc<Self>,
        ctx: &SetupContext,
        handler: impl Fn() -> bool + 'static,
    ) {
        let handler: ScopedBackHandler = Rc::new(handler);
        self.push_modal_scoped(handler.clone());
        let dispatch = Rc::clone(self);
        ctx.on_cleanup(move || {
            dispatch.remove_modal_scoped(&handler);
        });
    }

    #[cfg(test)]
    pub(crate) fn is_empty(&self) -> bool {
        self.handler.borrow().is_none()
            && self.modal_scoped.borrow().is_empty()
            && self.scoped.borrow().is_empty()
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

    #[test]
    fn mounted_screens_reuse_modal_priority_nested_lifo_removal_and_fallback() {
        use kale_core::{ContextKey, ReactiveScope, Show, Signal};
        use std::task::{Context, Waker};

        static MOUNT_BACK: ContextKey<Rc<BackDispatch>> = ContextKey::new();

        let scope = ReactiveScope::default();
        let root = SetupContext::new_root(&scope).component_id();
        let tick = || scope.tick(&mut Context::from_waker(Waker::noop()));

        let drawer_open = Rc::new(Cell::new(true));
        let detail_open = scope.create_signal(true);
        let nested_open = scope.create_signal(true);
        let log = Rc::new(RefCell::new(Vec::<&'static str>::new()));

        let dispatch = Rc::new(BackDispatch::new());
        let (mount_root, ()) = scope.setup_child(root, |ctx| {
            ctx.set_static_context(&MOUNT_BACK, dispatch.clone());

            // Modal handler mounted first (like NavigationDrawer).
            {
                let open = drawer_open.clone();
                let log = log.clone();
                let back = ctx.use_context(&MOUNT_BACK).unwrap().read();
                back.register_modal_scoped(ctx, move || {
                    log.borrow_mut().push("modal");
                    if open.get() {
                        open.set(false);
                        true
                    } else {
                        false
                    }
                });
            }

            // Outer screen handler.
            {
                let detail = detail_open.clone();
                let log = log.clone();
                let back = ctx.use_context(&MOUNT_BACK).unwrap().read();
                back.register_scoped(ctx, move || {
                    log.borrow_mut().push("outer");
                    if detail.read() {
                        detail.update_if_changes(false);
                        true
                    } else {
                        false
                    }
                });
            }

            // Nested screen mounted inside `Show` after both modal and outer.
            let nested = nested_open.clone();
            let log_nested = log.clone();
            ctx.child(Show::new(
                {
                    let nested = nested.clone();
                    move || nested.read()
                },
                move || {
                    let nested = nested.clone();
                    let log = log_nested.clone();
                    Box::new(move |inner_ctx: &mut SetupContext| {
                        let back = inner_ctx.use_context(&MOUNT_BACK).unwrap().read();
                        back.register_scoped(inner_ctx, move || {
                            log.borrow_mut().push("nested");
                            nested.update_if_changes(false);
                            true
                        });
                    })
                },
                || Box::new(()),
            ));
        });

        // 1. Modal runs ahead of nested and outer even though nested mounted later.
        assert!(dispatch.dispatch());
        assert_eq!(*log.borrow(), vec!["modal"]);

        // 2. Modal is closed; nested screen handles Back and unmounts itself on tick.
        log.borrow_mut().clear();
        assert!(dispatch.dispatch());
        assert_eq!(*log.borrow(), vec!["modal", "nested"]);
        tick();

        // 3. Nested handler was removed by Show disposal; outer handles Back next.
        log.borrow_mut().clear();
        assert!(dispatch.dispatch());
        assert_eq!(*log.borrow(), vec!["modal", "outer"]);
        tick();

        // 4. Every handler declines -> falls back to native host (`false`).
        log.borrow_mut().clear();
        assert!(!dispatch.dispatch());
        assert_eq!(*log.borrow(), vec!["modal", "outer"]);

        // 5. Disposing the mount clears all remaining handlers.
        scope.dispose_component(mount_root);
        assert!(dispatch.is_empty());
        assert!(!dispatch.dispatch());
    }

    #[test]
    fn two_mounts_stay_independent_and_disposal_and_remount_do_not_duplicate() {
        use kale_core::{ContextKey, ReactiveScope, Signal};

        struct DropCounter(Rc<Cell<usize>>);
        impl Drop for DropCounter {
            fn drop(&mut self) {
                self.0.set(self.0.get() + 1);
            }
        }

        static MOUNT_BACK: ContextKey<Rc<BackDispatch>> = ContextKey::new();

        let scope = ReactiveScope::default();
        let app_root = SetupContext::new_root(&scope).component_id();

        let primary_calls = Rc::new(Cell::new(0usize));
        let secondary_calls = Rc::new(Cell::new(0usize));
        let dropped_handlers = Rc::new(Cell::new(0usize));

        let mount = |calls: Rc<Cell<usize>>, consume: Rc<Cell<bool>>, drops: Rc<Cell<usize>>| {
            let dispatch = Rc::new(BackDispatch::new());
            let (mount_root, ()) = scope.setup_child(app_root, |ctx| {
                ctx.set_static_context(&MOUNT_BACK, dispatch.clone());
                let back = ctx.use_context(&MOUNT_BACK).unwrap().read();
                let guard = DropCounter(drops);
                back.register_scoped(ctx, move || {
                    let _keep = &guard;
                    calls.set(calls.get() + 1);
                    consume.get()
                });
            });
            (mount_root, dispatch)
        };

        let primary_consume = Rc::new(Cell::new(true));
        let secondary_consume = Rc::new(Cell::new(true));

        let (mount_a, dispatch_a) = mount(
            primary_calls.clone(),
            primary_consume.clone(),
            dropped_handlers.clone(),
        );
        let (mount_b, dispatch_b) = mount(
            secondary_calls.clone(),
            secondary_consume.clone(),
            dropped_handlers.clone(),
        );

        // Dispatching to mount A touches only mount A.
        assert!(dispatch_a.dispatch());
        assert_eq!(primary_calls.get(), 1);
        assert_eq!(secondary_calls.get(), 0);

        // Mount A declining falls back even while mount B still consumes.
        primary_consume.set(false);
        assert!(!dispatch_a.dispatch());
        assert_eq!(primary_calls.get(), 2);
        assert_eq!(secondary_calls.get(), 0);

        // Mount B still handles independently.
        assert!(dispatch_b.dispatch());
        assert_eq!(secondary_calls.get(), 1);

        // Disposing mount B releases its handler without touching mount A.
        scope.dispose_component(mount_b);
        assert_eq!(dropped_handlers.get(), 1);
        assert!(dispatch_b.is_empty());
        assert!(!dispatch_b.dispatch());
        assert_eq!(secondary_calls.get(), 1);

        // Disposing and remounting mount A releases the old handler and fires only once.
        scope.dispose_component(mount_a);
        assert_eq!(dropped_handlers.get(), 2);
        assert!(dispatch_a.is_empty());

        primary_consume.set(true);
        let (mount_a2, dispatch_a2) = mount(
            primary_calls.clone(),
            primary_consume.clone(),
            dropped_handlers.clone(),
        );
        assert!(dispatch_a2.dispatch());
        assert_eq!(primary_calls.get(), 3, "remounted handler must run once");

        scope.dispose_component(mount_a2);
        assert_eq!(dropped_handlers.get(), 3);
        assert!(dispatch_a2.is_empty());
    }
}
