#[cfg(all(target_os = "macos", feature = "appkit", feature = "test-utils"))]
fn main() {
    use block2::RcBlock;
    use futures::executor::block_on;
    use kale_ui_core::appkit::__share_test_support as support;
    use kale_ui_core::appkit::{SubjectShareActivity, can_share_with_subject, share_with_subject};
    use kale_ui_core::inter_app::{InterAppError, ShareContent, ShareOutcome};
    use objc2::AnyThread;
    use objc2::rc::{Retained, Weak};
    use objc2_app_kit::{
        NSApplication, NSImage, NSSharingContentScope, NSSharingService, NSSharingServiceDelegate,
        NSSharingServiceNameComposeEmail, NSSharingServiceNameUseAsDesktopPicture,
    };
    use objc2_foundation::{
        MainThreadMarker, NSArray, NSCocoaErrorDomain, NSError, NSSize, NSString, NSURL,
        NSUserCancelledError,
    };
    use std::cell::RefCell;
    use std::future::Future;
    use std::pin::pin;
    use std::ptr::NonNull;
    use std::rc::Rc;
    use std::task::{Context, Poll, Waker};

    let mtm = MainThreadMarker::new().expect("must run on the main thread");
    let _app = NSApplication::sharedApplication(mtm);

    // 1. Supported AppKit mail activity maps to NSSharingServiceNameComposeEmail.
    assert_eq!(SubjectShareActivity::ComposeEmail.service_name(), unsafe {
        NSSharingServiceNameComposeEmail
    });

    // 2. Text and URL preservation across all valid ShareContent combinations.
    {
        let text_only = support::build_items(ShareContent::text("Draft body")).unwrap();
        assert_eq!(text_only.len(), 1);
        let s = text_only
            .objectAtIndex(0)
            .downcast::<NSString>()
            .expect("expected NSString");
        assert_eq!(s.to_string(), "Draft body");

        let url_only = support::build_items(ShareContent::url("  https://kale.rs/docs  ")).unwrap();
        assert_eq!(url_only.len(), 1);
        let u = url_only
            .objectAtIndex(0)
            .downcast::<NSURL>()
            .expect("expected NSURL");
        assert_eq!(
            u.absoluteString().unwrap().to_string(),
            "https://kale.rs/docs"
        );

        let both = support::build_items(
            ShareContent::text("Draft body")
                .with_url("https://kale.rs/docs")
                .with_title("Ignored hint"),
        )
        .unwrap();
        assert_eq!(both.len(), 2);
        assert_eq!(
            both.objectAtIndex(0)
                .downcast::<NSString>()
                .expect("expected NSString")
                .to_string(),
            "Draft body"
        );
        assert_eq!(
            both.objectAtIndex(1)
                .downcast::<NSURL>()
                .expect("expected NSURL")
                .absoluteString()
                .unwrap()
                .to_string(),
            "https://kale.rs/docs"
        );

        let trimmed_text =
            support::build_items(ShareContent::text("   ").with_url("https://kale.rs")).unwrap();
        assert_eq!(trimmed_text.len(), 1);
        assert!(trimmed_text.objectAtIndex(0).downcast::<NSURL>().is_ok());

        let trimmed_url =
            support::build_items(ShareContent::text("Only text").with_url("   ")).unwrap();
        assert_eq!(trimmed_url.len(), 1);
        assert!(trimmed_url.objectAtIndex(0).downcast::<NSString>().is_ok());
    }

    // 3. Real ComposeEmail NSSharingService sets subject and preserves text + URL.
    {
        let payload = ShareContent::text("Draft body")
            .with_url("https://kale.rs")
            .with_title("Ignored hint");
        let available = can_share_with_subject(SubjectShareActivity::ComposeEmail, &payload)
            .expect("valid payload must check availability without error");

        if let Ok((service, items)) = support::prepare_service(
            SubjectShareActivity::ComposeEmail,
            "  Quarterly Update  ",
            payload.clone(),
        ) {
            assert_eq!(
                service.subject().map(|s| s.to_string()),
                Some("Quarterly Update".to_string())
            );
            assert_eq!(items.len(), 2);
            assert_eq!(
                unsafe { service.canPerformWithItems(Some(&items)) },
                available
            );
        } else {
            assert!(!available);
        }
    }

    // Helper to build a real NSSharingService backed by a custom handler block
    // so we exercise the real AppKit delegate without launching Mail.app.
    fn custom_service(
        mtm: MainThreadMarker,
        on_perform: impl Fn(&NSSharingService) + 'static,
    ) -> Retained<NSSharingService> {
        let image = NSImage::initWithSize(NSImage::alloc(), NSSize::new(16.0, 16.0));
        let slot = Rc::new(RefCell::new(None::<Weak<NSSharingService>>));
        let slot_for_block = slot.clone();
        let handler = RcBlock::new(move || {
            let service = slot_for_block
                .borrow()
                .as_ref()
                .and_then(Weak::load)
                .expect("service installed before perform");
            on_perform(&service);
        });
        let service = NSSharingService::initWithTitle_image_alternateImage_handler(
            NSSharingService::alloc(),
            &NSString::from_str("Kale Test Mail"),
            &image,
            None,
            &handler,
        );
        let _ = mtm;
        slot.replace(Some(Weak::from_retained(&service)));
        service
    }

    // 4. Simulate the success callback inside the custom handler, just like
    //    cancellation and failure below. The test has no running AppKit event loop.
    {
        let observed_subject: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
        let observed_subject_cb = observed_subject.clone();
        let service = custom_service(mtm, move |svc| {
            observed_subject_cb.replace(svc.subject().map(|s| s.to_string()));
            let delegate = svc.delegate(mtm).expect("delegate must be attached");
            let empty = NSArray::new();
            let mut scope = NSSharingContentScope::Item;
            let _ = unsafe {
                delegate.sharingService_sourceWindowForShareItems_sharingContentScope(
                    svc,
                    &empty,
                    NonNull::from(&mut scope),
                )
            };
            unsafe { delegate.sharingService_didShareItems(svc, &empty) };
        });
        let outcome = block_on(support::perform_with_service(
            Some(service.clone()),
            "Quarterly Update",
            ShareContent::text("Draft body").with_url("https://kale.rs"),
        ));
        assert_eq!(outcome, Ok(ShareOutcome::Completed));
        assert_eq!(
            observed_subject.borrow().as_deref(),
            Some("Quarterly Update")
        );
        assert!(
            service.delegate(mtm).is_none(),
            "delegate must be cleared after completion"
        );
    }

    // 5. Cancellation: NSUserCancelledError in NSCocoaErrorDomain maps to
    //    ShareOutcome::Cancelled and detaches the delegate.
    {
        let service = custom_service(mtm, move |svc| {
            let delegate = svc.delegate(mtm).expect("delegate must be attached");
            let empty = NSArray::new();
            let err = NSError::new(NSUserCancelledError, unsafe { NSCocoaErrorDomain });
            unsafe {
                delegate.sharingService_didFailToShareItems_error(svc, &empty, &err);
            }
        });
        let outcome = block_on(support::perform_with_service(
            Some(service.clone()),
            "Cancel Draft",
            ShareContent::text("Draft body"),
        ));
        assert_eq!(outcome, Ok(ShareOutcome::Cancelled));
        assert!(service.delegate(mtm).is_none());
    }

    // 6. Native error: non-cancellation NSError maps to InterAppError::Native.
    {
        let service = custom_service(mtm, move |svc| {
            let delegate = svc.delegate(mtm).expect("delegate must be attached");
            let empty = NSArray::new();
            let err = NSError::new(1234, unsafe { NSCocoaErrorDomain });
            unsafe {
                delegate.sharingService_didFailToShareItems_error(svc, &empty, &err);
            }
        });
        let outcome = block_on(support::perform_with_service(
            Some(service.clone()),
            "Failing Draft",
            ShareContent::text("Draft body"),
        ));
        assert!(matches!(outcome, Err(InterAppError::Native(_))));
        assert!(service.delegate(mtm).is_none());
    }

    // 7. Dropping a pending share future detaches the delegate cleanly.
    {
        let service = custom_service(mtm, |_svc| {});
        {
            let mut fut = pin!(support::await_attached_delegate(service.clone()));
            let mut cx = Context::from_waker(Waker::noop());
            assert!(matches!(fut.as_mut().poll(&mut cx), Poll::Pending));
            assert!(service.delegate(mtm).is_some());
        }
        assert!(
            service.delegate(mtm).is_none(),
            "dropping the pending future must detach NSSharingService.delegate"
        );
    }

    // 8. No compatible activity available: None service or canPerformWithItems == false
    //    both return InterAppError::Unavailable.
    {
        assert_eq!(
            block_on(support::perform_with_service(
                None,
                "Subject",
                ShareContent::text("Draft body"),
            )),
            Err(InterAppError::Unavailable)
        );

        // UseAsDesktopPicture cannot handle plain text, exercising the real
        // AppKit `canPerformWithItems == false` branch.
        if let Some(desktop_picture) = NSSharingService::sharingServiceNamed(unsafe {
            NSSharingServiceNameUseAsDesktopPicture
        }) {
            let text_items = support::build_items(ShareContent::text("Not an image")).unwrap();
            if !unsafe { desktop_picture.canPerformWithItems(Some(&text_items)) } {
                assert_eq!(
                    block_on(support::perform_with_service(
                        Some(desktop_picture),
                        "Subject",
                        ShareContent::text("Not an image"),
                    )),
                    Err(InterAppError::Unavailable)
                );
            }
        }
    }

    // 9. Payload and subject validation.
    {
        assert_eq!(
            can_share_with_subject(SubjectShareActivity::ComposeEmail, &ShareContent::default()),
            Err(InterAppError::EmptyShareContent)
        );
        assert!(matches!(
            can_share_with_subject(
                SubjectShareActivity::ComposeEmail,
                &ShareContent::url("not-a-url")
            ),
            Err(InterAppError::InvalidUrl(_))
        ));
        assert_eq!(
            block_on(share_with_subject(
                SubjectShareActivity::ComposeEmail,
                "Subject",
                ShareContent::default(),
            )),
            Err(InterAppError::EmptyShareContent)
        );
        assert!(matches!(
            block_on(share_with_subject(
                SubjectShareActivity::ComposeEmail,
                "   ",
                ShareContent::text("Draft body"),
            )),
            Err(InterAppError::Native(_))
        ));
    }

    // 10. Off-main-thread calls report InterAppError::Unavailable cleanly.
    {
        let bg = std::thread::spawn(|| {
            let check = can_share_with_subject(
                SubjectShareActivity::ComposeEmail,
                &ShareContent::text("Draft"),
            );
            let share = block_on(share_with_subject(
                SubjectShareActivity::ComposeEmail,
                "Subject",
                ShareContent::text("Draft"),
            ));
            (check, share)
        })
        .join()
        .unwrap();
        assert_eq!(bg.0, Err(InterAppError::Unavailable));
        assert_eq!(bg.1, Err(InterAppError::Unavailable));
    }

    // Direct error classification check.
    {
        let cancelled = NSError::new(NSUserCancelledError, unsafe { NSCocoaErrorDomain });
        assert_eq!(
            support::classify_error(&cancelled),
            Ok(ShareOutcome::Cancelled)
        );
        let other = NSError::new(42, unsafe { NSCocoaErrorDomain });
        assert!(matches!(
            support::classify_error(&other),
            Err(InterAppError::Native(_))
        ));
    }
}

#[cfg(not(all(target_os = "macos", feature = "appkit", feature = "test-utils")))]
fn main() {}
