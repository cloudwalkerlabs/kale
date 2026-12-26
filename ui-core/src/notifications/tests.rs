use super::*;
use futures::channel::oneshot;
use futures::future::FutureExt;
use kale_core::ReactiveScope;
use std::task::Context;

#[derive(Clone, Default)]
struct Fake {
    operations: Rc<RefCell<Vec<Option<u64>>>>,
    pending: Rc<RefCell<Option<oneshot::Receiver<()>>>>,
}

impl Backend for Fake {
    fn permission(&self, _: bool) -> Task<NotificationPermission> {
        Box::pin(async { Ok(NotificationPermission::Granted) })
    }

    fn post(&self, _: NotificationId, content: NotificationContent) -> Task<()> {
        self.operations.borrow_mut().push(Some(content.revision));
        let pending = self.pending.take();
        async move {
            if let Some(done) = pending {
                done.await.map_err(|_| NotificationError::Unavailable)?;
            }
            Ok(())
        }
        .boxed_local()
    }

    fn withdraw(&self, _: NotificationId) -> Task<()> {
        self.operations.borrow_mut().push(None);
        Box::pin(async { Ok(()) })
    }
}

fn tick(ctx: &SetupContext) {
    // A signal effect wakes the async worker for the next tick.
    let mut context = Context::from_waker(futures::task::noop_waker_ref());
    ctx.scope().tick(&mut context);
    ctx.scope().tick(&mut context);
}

fn content(revision: u64) -> Option<NotificationContent> {
    Some(NotificationContent {
        revision,
        title: "Inbox".into(),
        body: "New mail".into(),
    })
}

#[test]
fn restored_revision_stays_dismissed_until_a_new_arrival() {
    let ctx = SetupContext::new_root(&ReactiveScope::default());
    let fake = Fake::default();
    Notifications::install(&ctx, fake.clone(), OpenEvents::new());
    let service = use_notifications(&ctx).unwrap();
    let desired = ctx.create_signal(content(4));
    let id = NotificationId::new(1);
    service
        .bind(&ctx, id, desired.clone(), Some(4), |_| {})
        .unwrap();
    assert_eq!(
        service.bind(&ctx, id, desired.clone(), None, |_| {}),
        Err(NotificationError::AlreadyBound)
    );
    tick(&ctx);
    assert!(fake.operations.borrow().is_empty());
    desired.update(content(5));
    tick(&ctx);
    desired.update(content(5));
    tick(&ctx);
    desired.update(None);
    tick(&ctx);
    desired.update(content(5));
    tick(&ctx);
    assert_eq!(*fake.operations.borrow(), [Some(5), None]);
}

#[test]
fn withdrawal_waits_for_the_post_and_skips_superseded_revisions() {
    let ctx = SetupContext::new_root(&ReactiveScope::default());
    let fake = Fake::default();
    let (done, pending) = oneshot::channel();
    fake.pending.replace(Some(pending));
    Notifications::install(&ctx, fake.clone(), OpenEvents::new());
    let desired = ctx.create_signal(content(1));
    let results = Rc::new(RefCell::new(Vec::new()));
    use_notifications(&ctx)
        .unwrap()
        .bind(&ctx, NotificationId::new(1), desired.clone(), None, {
            let results = results.clone();
            move |result| results.borrow_mut().push(result)
        })
        .unwrap();
    tick(&ctx);
    desired.update(content(2));
    tick(&ctx);
    desired.update(None);
    tick(&ctx);
    assert_eq!(*fake.operations.borrow(), [Some(1)]);
    done.send(()).unwrap();
    tick(&ctx);
    assert_eq!(*fake.operations.borrow(), [Some(1), None]);
    assert_eq!(*results.borrow(), [Ok(Some(1)), Ok(None)]);
}

#[test]
fn failed_submission_does_not_advance_the_saved_revision() {
    let ctx = SetupContext::new_root(&ReactiveScope::default());
    let fake = Fake::default();
    let (done, pending) = oneshot::channel();
    fake.pending.replace(Some(pending));
    Notifications::install(&ctx, fake.clone(), OpenEvents::new());
    let desired = ctx.create_signal(content(1));
    let results = Rc::new(RefCell::new(Vec::new()));
    use_notifications(&ctx)
        .unwrap()
        .bind(&ctx, NotificationId::new(1), desired.clone(), None, {
            let results = results.clone();
            move |result| results.borrow_mut().push(result)
        })
        .unwrap();
    drop(done);
    tick(&ctx);
    desired.update(None);
    tick(&ctx);
    desired.update(content(1));
    tick(&ctx);
    assert_eq!(
        *results.borrow(),
        [Err(NotificationError::Unavailable), Ok(None), Ok(Some(1))]
    );
}

#[test]
fn taps_wait_for_a_handler_and_survive_cleanup_during_dispatch() {
    let ctx = SetupContext::new_root(&ReactiveScope::default());
    let events = OpenEvents::new();
    let sender = events.sender.clone();
    sender.open("invalid");
    sender.open("0000000000000001");
    sender.open("0000000000000002");
    Notifications::install(&ctx, Fake::default(), events);
    tick(&ctx);
    let service = use_notifications(&ctx).unwrap();
    let child = ctx.new_child();
    let first = child.component_id();
    let scope = ctx.scope();
    let taps = Rc::new(RefCell::new(Vec::new()));
    service
        .on_open(&child, {
            let taps = taps.clone();
            move |id| {
                taps.borrow_mut().push(id.value());
                scope.dispose_component(first);
                sender.open("0000000000000002");
            }
        })
        .unwrap();
    tick(&ctx);
    assert_eq!(*taps.borrow(), [1]);
    service
        .on_open(&ctx, {
            let taps = taps.clone();
            move |id| taps.borrow_mut().push(id.value())
        })
        .unwrap();
    tick(&ctx);
    assert_eq!(*taps.borrow(), [1, 2, 2]);
}

#[test]
fn disposing_a_binding_inside_on_result_stops_buffered_operations() {
    let ctx = SetupContext::new_root(&ReactiveScope::default());
    let fake = Fake::default();
    let (done, pending) = oneshot::channel();
    fake.pending.replace(Some(pending));
    Notifications::install(&ctx, fake.clone(), OpenEvents::new());
    let child = ctx.new_child();
    let child_id = child.component_id();
    let scope = ctx.scope();
    let desired = ctx.create_signal(content(1));
    let id = NotificationId::new(1);
    let service = use_notifications(&ctx).unwrap();
    service
        .bind(&child, id, desired.clone(), None, move |_| {
            scope.dispose_component(child_id);
        })
        .unwrap();
    tick(&ctx);
    desired.update(None);
    tick(&ctx);
    assert_eq!(*fake.operations.borrow(), [Some(1)]);
    done.send(()).unwrap();
    tick(&ctx);
    assert_eq!(*fake.operations.borrow(), [Some(1)]);
    // The disposed binding also released its ID for reuse.
    assert!(service.bind(&ctx, id, desired, None, |_| {}).is_ok());
}
