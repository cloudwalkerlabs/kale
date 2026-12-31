#![cfg(feature = "test-utils")]

use kale::notifications::{
    NotificationContent, NotificationError, NotificationId, NotificationPermission,
    use_notifications,
};
use kale::prelude::{ResourceState, Signal};
use kale::testing::{MockNotifications, NotificationOperation, TestHarness};
use std::cell::Cell;
use std::rc::Rc;

fn arrival(revision: u64) -> NotificationContent {
    NotificationContent {
        revision,
        title: "Inbox".into(),
        body: "New mail".into(),
    }
}

#[test]
fn notifications_are_opt_in() {
    let harness = TestHarness::new(|ctx| assert!(use_notifications(ctx).is_none()));
    assert!(!harness.trigger_notification_tap(NotificationId::new(1)));
}

#[test]
fn mailbox_restores_submits_and_opens_notifications() {
    let inbox = NotificationId::new(1);
    let mock = MockNotifications::default();
    mock.set_permission(Ok(NotificationPermission::Unknown));
    let mut desired = None;
    let mut permission = None;
    let saved = Rc::new(Cell::new(4));
    let error = Rc::new(Cell::new(None));
    let opened = Rc::new(Cell::new(None));

    let harness = TestHarness::with_notifications(mock.clone(), |ctx| {
        let service = use_notifications(ctx).unwrap();
        let permissions = service.clone();
        permission = Some(ctx.create_resource((), move |()| {
            let permissions = permissions.clone();
            async move { permissions.permission().await }
        }));
        let mailbox = ctx.create_signal(Some(arrival(saved.get())));
        desired = Some(mailbox.clone());
        let saved = saved.clone();
        let error = error.clone();
        service
            .bind(
                ctx,
                inbox,
                mailbox,
                Some(saved.get()),
                move |result| match result {
                    Ok(Some(revision)) => saved.set(revision),
                    Ok(None) => {}
                    Err(reason) => error.set(Some(reason)),
                },
            )
            .unwrap();
        let opened = opened.clone();
        service
            .on_open(ctx, move |id| opened.set(Some(id)))
            .unwrap();
    });
    let desired = desired.unwrap();
    assert_eq!(
        permission.unwrap().read(),
        ResourceState::Ready(Ok(NotificationPermission::Unknown))
    );
    assert!(mock.operations().is_empty());

    // The binding effect queues the change for the async worker.
    let update = |content| {
        desired.update(content);
        harness.tick();
        harness.tick();
    };
    update(Some(arrival(5)));
    assert_eq!(saved.get(), 5);
    assert_eq!(
        mock.operations(),
        [NotificationOperation::Post(inbox, arrival(5))]
    );

    assert!(harness.trigger_notification_tap(inbox));
    assert_eq!(opened.take(), Some(inbox));
    harness.tick();
    assert_eq!(opened.get(), None);

    mock.set_post_result(Err(NotificationError::Unavailable));
    update(Some(arrival(6)));
    assert_eq!(error.take(), Some(NotificationError::Unavailable));
    assert_eq!(saved.get(), 5);

    mock.set_withdraw_result(Err(NotificationError::Denied));
    update(None);
    assert_eq!(error.take(), Some(NotificationError::Denied));
    assert_eq!(
        mock.operations(),
        [
            NotificationOperation::Post(inbox, arrival(5)),
            NotificationOperation::Post(inbox, arrival(6)),
            NotificationOperation::Withdraw(inbox),
        ]
    );
    harness.dispose();
}
