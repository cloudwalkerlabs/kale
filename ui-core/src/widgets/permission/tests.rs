use super::*;
use crate::mock::{MockPermissions, MockPlatform, TestHarness};
use kale_core::ReactiveScope;
use std::cell::Cell;
use std::task::{Context, Waker};

#[test]
fn check_is_passive_and_requests_are_deferred_and_exclusive() {
    let results = Rc::new(RefCell::new(Vec::new()));
    let mut mock = None;
    let harness = TestHarness::new(|ctx| {
        let permissions = MockPermissions::from_context(ctx);
        let mic = MockPlatform::permission(ctx, Permission::Microphone);
        let camera = MockPlatform::permission(ctx, Permission::Camera);
        assert_eq!(mic.check(), Ok(PermissionStatus::NotGranted));
        assert_eq!(permissions.pending(), None);
        let results = results.clone();
        mic.request(move |result| {
            results.borrow_mut().push(result);
            let results = results.clone();
            camera
                .request(move |result| results.borrow_mut().push(result))
                .unwrap();
        })
        .unwrap();
        assert_eq!(
            mic.clone().request(|_| unreachable!()),
            Err(PermissionError::Busy)
        );
        assert_eq!(permissions.pending(), Some(Permission::Microphone));
        permissions.set(Permission::Camera, Ok(PermissionStatus::Granted));
        mock = Some(permissions);
    });
    let mock = mock.unwrap();
    mock.respond(Ok(PermissionStatus::NotGranted));
    assert!(results.borrow().is_empty());
    harness.tick();
    assert_eq!(*results.borrow(), [Ok(PermissionStatus::NotGranted)]);
    assert_eq!(mock.pending(), None);
    harness.tick();
    assert_eq!(
        *results.borrow(),
        [
            Ok(PermissionStatus::NotGranted),
            Ok(PermissionStatus::Granted)
        ]
    );
}

#[test]
fn disposal_detaches_the_callback_but_keeps_the_host_busy_until_completion() {
    let scope = ReactiveScope::new();
    let root = SetupContext::new_root(&scope);
    MockPermissions::install(&root);
    let mock = MockPermissions::from_context(&root);
    let (id, mic) = scope.setup_child(root.component_id(), |ctx| {
        MockPlatform::permission(ctx, Permission::Microphone)
    });
    let camera = MockPlatform::permission(&root, Permission::Camera);
    let captured = Rc::new(());
    let weak = Rc::downgrade(&captured);
    mic.request(move |_| {
        drop(captured);
        panic!("callback reached a disposed component");
    })
    .unwrap();
    let mut context = Context::from_waker(Waker::noop());
    scope.tick(&mut context);
    scope.dispose_component(id);
    assert!(weak.upgrade().is_none());
    assert_eq!(mic.check(), Err(PermissionError::Disposed));
    assert_eq!(
        mic.request(|_| unreachable!()),
        Err(PermissionError::Disposed)
    );
    assert_eq!(
        camera.request(|_| unreachable!()),
        Err(PermissionError::Busy)
    );
    mock.respond(Ok(PermissionStatus::Granted));
    camera.request(|_| {}).unwrap();
    assert_eq!(mock.pending(), Some(Permission::Camera));
    scope.tick(&mut context);
}

#[test]
fn failed_launch_releases_the_slot_and_worker_completion_rechecks_access() {
    let scope = ReactiveScope::new();
    let ctx = SetupContext::new_root(&scope);
    let status = Rc::new(Cell::new(PermissionStatus::NotGranted));
    let launch = Rc::new(RefCell::new(None));
    let fail = Cell::new(true);
    let mic = PermissionHandle::new(
        &ctx,
        Backend {
            slot: Slot::default(),
            check: Box::new({
                let status = status.clone();
                move || {
                    Ok(match status.get() {
                        PermissionStatus::NotGranted => Access::Promptable,
                        value => Access::Decided(value),
                    })
                }
            }),
            launch: Box::new({
                let launch = launch.clone();
                move |finish| {
                    if fail.replace(false) {
                        return Err(PermissionError::MissingDeclaration);
                    }
                    launch.replace(Some(finish));
                    Ok(())
                }
            }),
        },
    );
    assert_eq!(
        mic.request(|_| unreachable!()),
        Err(PermissionError::MissingDeclaration)
    );
    let called = Rc::new(Cell::new(false));
    mic.request({
        let called = called.clone();
        move |result| {
            assert_eq!(result, Ok(PermissionStatus::Restricted));
            called.set(true);
        }
    })
    .unwrap();
    let mut context = Context::from_waker(Waker::noop());
    scope.tick(&mut context);
    std::thread::spawn(launch.take().unwrap()).join().unwrap();
    assert!(!called.get());
    status.set(PermissionStatus::Restricted);
    scope.tick(&mut context);
    assert!(called.get());
}
