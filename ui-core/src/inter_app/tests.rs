use super::*;
use futures::executor::block_on;
use kale_core::ReactiveScope;
use std::task::Context;

#[derive(Clone)]
struct Fake {
    opened_urls: Rc<RefCell<Vec<String>>>,
    shared: Rc<RefCell<Vec<ShareContent>>>,
    open_result: Rc<RefCell<Result<bool, InterAppError>>>,
    share_result: Rc<RefCell<Result<ShareOutcome, InterAppError>>>,
}

impl Fake {
    fn new() -> Self {
        Self {
            opened_urls: Rc::new(RefCell::new(Vec::new())),
            shared: Rc::new(RefCell::new(Vec::new())),
            open_result: Rc::new(RefCell::new(Ok(true))),
            share_result: Rc::new(RefCell::new(Ok(ShareOutcome::Dispatched))),
        }
    }
}

impl Backend for Fake {
    fn open_url(&self, url: String) -> Task<bool> {
        self.opened_urls.borrow_mut().push(url);
        let result = self.open_result.borrow().clone();
        Box::pin(async move { result })
    }

    fn share(&self, content: ShareContent) -> Task<ShareOutcome> {
        self.shared.borrow_mut().push(content);
        let result = self.share_result.borrow().clone();
        Box::pin(async move { result })
    }
}

fn tick(ctx: &SetupContext) {
    let mut context = Context::from_waker(futures::task::noop_waker_ref());
    ctx.scope().tick(&mut context);
    ctx.scope().tick(&mut context);
}

#[test]
fn open_url_validates_scheme_and_dispatches() {
    let ctx = SetupContext::new_root(&ReactiveScope::default());
    let fake = Fake::new();
    ExternalApps::install(&ctx, fake.clone(), ActivationEvents::new());
    let apps = use_external_apps(&ctx).unwrap();

    assert!(matches!(
        block_on(apps.open_url("")),
        Err(InterAppError::InvalidUrl(_))
    ));
    assert!(matches!(
        block_on(apps.open_url("not-a-url")),
        Err(InterAppError::InvalidUrl(_))
    ));
    assert!(matches!(
        block_on(apps.open_url("https://example.com/with space")),
        Err(InterAppError::InvalidUrl(_))
    ));
    assert!(matches!(
        block_on(apps.open_url("123://bad-scheme")),
        Err(InterAppError::InvalidUrl(_))
    ));

    assert_eq!(
        block_on(apps.open_url("  https://github.com/cloudwalkerlabs/kale  ")),
        Ok(true)
    );
    assert_eq!(block_on(apps.open_url("mailto:hi@example.com")), Ok(true));
    assert_eq!(
        *fake.opened_urls.borrow(),
        vec![
            "https://github.com/cloudwalkerlabs/kale".to_string(),
            "mailto:hi@example.com".to_string(),
        ]
    );
}

#[test]
fn share_rejects_empty_and_normalizes_payload() {
    let ctx = SetupContext::new_root(&ReactiveScope::default());
    let fake = Fake::new();
    ExternalApps::install(&ctx, fake.clone(), ActivationEvents::new());
    let apps = use_external_apps(&ctx).unwrap();

    assert_eq!(
        block_on(apps.share(ShareContent::default())),
        Err(InterAppError::EmptyShareContent)
    );
    assert_eq!(
        block_on(apps.share(ShareContent::text("   "))),
        Err(InterAppError::EmptyShareContent)
    );
    assert!(matches!(
        block_on(apps.share(ShareContent::url("not-valid"))),
        Err(InterAppError::InvalidUrl(_))
    ));

    let payload = ShareContent::text("Hello Kale")
        .with_url("https://example.com/docs")
        .with_title("Greeting");
    assert_eq!(
        payload.combined_text(),
        "Hello Kale\nhttps://example.com/docs"
    );
    assert_eq!(
        block_on(apps.share(payload.clone())),
        Ok(ShareOutcome::Dispatched)
    );
    assert_eq!(*fake.shared.borrow(), vec![payload]);
}

#[test]
fn cold_start_activations_drain_in_fifo_order_and_survive_handler_swap() {
    let scope = ReactiveScope::default();
    let root = SetupContext::new_root(&scope);
    let events = ActivationEvents::new();
    let sender = events.sender.clone();

    // Enqueue before setup completes (cold start).
    assert!(sender.open_url("kale-demo://item/1"));
    assert!(sender.open_url("kale-demo://item/2"));
    assert!(!sender.open_url("   "));
    assert!(!sender.open_url("kale-demo://bad\nline"));
    assert!(!sender.open_url("not-a-url"));
    assert!(!sender.open_url("kale-demo://bad\u{a0}link"));

    ExternalApps::install(&root, Fake::new(), events);
    tick(&root);

    let apps = use_external_apps(&root).unwrap();
    let first_child = root.new_child();
    let seen = Rc::new(RefCell::new(Vec::new()));
    apps.on_activation(&first_child, {
        let seen = seen.clone();
        move |event| {
            seen.borrow_mut().push(event);
        }
    })
    .unwrap();
    assert_eq!(
        apps.on_activation(&first_child, |_| {}),
        Err(InterAppError::HandlerAlreadyRegistered)
    );
    tick(&root);

    assert_eq!(
        *seen.borrow(),
        vec![
            ActivationEvent::OpenUrl("kale-demo://item/1".into()),
            ActivationEvent::OpenUrl("kale-demo://item/2".into()),
        ]
    );

    let (sub_id, ()) = scope.setup_child(root.component_id(), |ctx| {
        let events = ActivationEvents::new();
        let sender = events.sender.clone();
        ExternalApps::install(ctx, Fake::new(), events);
        let apps = use_external_apps(ctx).unwrap();
        let received = Rc::new(RefCell::new(Vec::new()));
        let (h1, ()) = scope.setup_child(ctx.component_id(), |hctx| {
            apps.on_activation(hctx, {
                let received = received.clone();
                move |event| received.borrow_mut().push(event)
            })
            .unwrap();
        });
        assert!(sender.open_url("kale-demo://first"));
        tick(ctx);
        assert_eq!(
            *received.borrow(),
            vec![ActivationEvent::OpenUrl("kale-demo://first".into())]
        );

        scope.dispose_component(h1);
        assert!(sender.open_url("kale-demo://buffered"));
        tick(ctx);
        assert_eq!(received.borrow().len(), 1);

        let (_h2, ()) = scope.setup_child(ctx.component_id(), |hctx| {
            apps.on_activation(hctx, {
                let received = received.clone();
                move |event| received.borrow_mut().push(event)
            })
            .unwrap();
        });
        tick(ctx);
        assert_eq!(
            *received.borrow(),
            vec![
                ActivationEvent::OpenUrl("kale-demo://first".into()),
                ActivationEvent::OpenUrl("kale-demo://buffered".into()),
            ]
        );
    });
    scope.dispose_component(sub_id);
}

#[test]
fn test_harness_exposes_external_apps_service() {
    use crate::mock::TestHarness;

    let seen = Rc::new(RefCell::new(Vec::new()));
    let apps_slot: Rc<RefCell<Option<ExternalApps>>> = Rc::new(RefCell::new(None));
    let harness = TestHarness::new({
        let seen = seen.clone();
        let apps_slot = apps_slot.clone();
        move |ctx| {
            let apps = use_external_apps(ctx).expect("TestHarness installs ExternalApps");
            apps.on_activation(ctx, move |event| seen.borrow_mut().push(event))
                .unwrap();
            apps_slot.replace(Some(apps));
        }
    });

    let apps = apps_slot.borrow().clone().unwrap();
    assert_eq!(block_on(apps.open_url("https://kale.rs")), Ok(true));
    assert_eq!(
        block_on(apps.share(ShareContent::text("Hello").with_url("https://kale.rs"))),
        Ok(ShareOutcome::Completed)
    );
    assert_eq!(harness.opened_urls(), vec!["https://kale.rs".to_string()]);
    assert_eq!(
        harness.shared_contents(),
        vec![ShareContent::text("Hello").with_url("https://kale.rs")]
    );

    harness.trigger_activation(ActivationEvent::OpenUrl("kale-demo://open/42".into()));
    assert_eq!(
        *seen.borrow(),
        vec![ActivationEvent::OpenUrl("kale-demo://open/42".into())]
    );
}

#[test]
fn normalize_share_subject_trims_and_rejects_blank() {
    assert_eq!(
        normalize_share_subject("  Quarterly Update  ".into()),
        Ok("Quarterly Update".to_string())
    );
    assert!(matches!(
        normalize_share_subject(String::new()),
        Err(InterAppError::Native(_))
    ));
    assert!(matches!(
        normalize_share_subject(" \t\n ".into()),
        Err(InterAppError::Native(_))
    ));
}

#[test]
fn targeted_uikit_subject_and_completion_classification() {
    const MAIL: &str = "com.apple.UIKit.activity.Mail";
    const MESSAGE: &str = "com.apple.UIKit.activity.Message";
    const THIRD_PARTY: &str = "com.example.ThirdParty.ShareExtension";

    // Subject is supplied only to the targeted Mail activity.
    assert_eq!(subject_for_activity(MAIL, Some(MAIL), "Subject"), "Subject");
    assert_eq!(subject_for_activity(MAIL, Some(MESSAGE), "Subject"), "");
    assert_eq!(subject_for_activity(MAIL, Some(THIRD_PARTY), "Subject"), "");
    assert_eq!(subject_for_activity(MAIL, None, "Subject"), "");

    // Completion outcomes for supported Mail, cancellation, unsupported targets, and errors.
    assert_eq!(
        classify_targeted_activity_completion(MAIL, Some(MAIL), true, None),
        Ok(ShareOutcome::Completed)
    );
    assert_eq!(
        classify_targeted_activity_completion(MAIL, Some(MAIL), false, None),
        Ok(ShareOutcome::Cancelled)
    );
    // When Mail is unavailable in the share sheet and the user dismisses it.
    assert_eq!(
        classify_targeted_activity_completion(MAIL, None, false, None),
        Ok(ShareOutcome::Cancelled)
    );
    // Completing an unexcluded third-party activity cannot guarantee Mail subject delivery.
    assert_eq!(
        classify_targeted_activity_completion(MAIL, Some(THIRD_PARTY), true, None),
        Err(InterAppError::Unsupported)
    );
    assert_eq!(
        classify_targeted_activity_completion(MAIL, None, true, None),
        Err(InterAppError::Unsupported)
    );
    assert_eq!(
        classify_targeted_activity_completion(MAIL, Some(MAIL), false, Some("failed".into())),
        Err(InterAppError::Native("failed".into()))
    );
}
