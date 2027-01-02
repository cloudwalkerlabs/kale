#[cfg(target_os = "macos")]
fn main() {
    use block2::RcBlock;
    use kale_core::{IntoSignal, SetupContext, Show, Signal};
    use kale_ui_core::appkit::flex::Flex;
    use kale_ui_core::appkit::mount_view;
    use kale_ui_core::appkit::text_view::TextInput;
    use kale_ui_core::widgets::{
        CommonModifiers, Edit, EditDecision, EditOrigin, Flex as _, FlexDirection, FlexProps,
        Modifier, Selection, TextEditor, TextInput as _, WithModifier,
    };
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2_app_kit::{
        NSApplication, NSControl, NSTextInputClient, NSTextView, NSView,
        NSViewFrameDidChangeNotification,
    };
    use objc2_foundation::{
        MainThreadMarker, NSNotFound, NSNotification, NSNotificationCenter, NSRange, NSSize,
        NSString,
    };
    use std::cell::RefCell;
    use std::ptr::NonNull;
    use std::rc::Rc;
    use std::task::{Context, Waker};

    fn utf16_len(s: &str) -> usize {
        s.encode_utf16().count()
    }

    fn observe_frame(
        ctx: &SetupContext,
        text_view: &Retained<NSTextView>,
        on_change: impl Fn(&NSTextView) + 'static,
    ) {
        text_view.setPostsFrameChangedNotifications(true);
        let center = NSNotificationCenter::defaultCenter();
        let callback = RcBlock::new(move |notification: NonNull<NSNotification>| {
            // SAFETY: AppKit passes a valid NSNotification on the main thread.
            let notification = unsafe { notification.as_ref() };
            if let Some(obj) = notification.object()
                && let Ok(view) = obj.downcast::<NSTextView>()
            {
                on_change(&view);
            }
        });
        // SAFETY: NSViewFrameDidChangeNotification is delivered on the main thread;
        // `on_cleanup` removes the observer on that thread.
        let observer = unsafe {
            center.addObserverForName_object_queue_usingBlock(
                Some(NSViewFrameDidChangeNotification),
                Some(text_view.as_ref()),
                None,
                &callback,
            )
        };
        ctx.on_cleanup(move || unsafe {
            center.removeObserver(observer.as_ref());
        });
    }

    let mtm = MainThreadMarker::new().expect("must run on the main thread");
    let _app = NSApplication::sharedApplication(mtm);
    let parent = NSView::new(mtm);
    parent.setFrameSize(NSSize::new(400.0, 200.0));

    let setup_order = Rc::new(RefCell::new(Vec::new()));
    let observed_sizes = Rc::new(RefCell::new(Vec::new()));
    let filter_calls = Rc::new(RefCell::new(Vec::<(EditOrigin, String)>::new()));
    let handle: Rc<RefCell<Option<Retained<NSTextView>>>> = Rc::new(RefCell::new(None));
    let mut state = None;

    let mounted = mount_view(&parent, |ctx| {
        let visible = ctx.create_signal(true);
        let font_size = ctx.create_signal(15.0_f64);
        let filter_calls_inner = filter_calls.clone();
        // Reject edits containing '!' and uppercase 'x' -> 'X' to verify both
        // rejection and replacement through typing and IME commit.
        let editor =
            TextEditor::new(ctx, "hello").with_edit_filter_origin(move |_, edit, origin| {
                filter_calls_inner
                    .borrow_mut()
                    .push((origin, edit.text.clone()));
                if edit.text.contains('!') {
                    EditDecision::Reject
                } else if edit.text.contains('x') {
                    EditDecision::Replace(Edit::new(
                        edit.range.clone(),
                        edit.text.replace('x', "X"),
                    ))
                } else {
                    EditDecision::Accept
                }
            });
        editor.set_selection(Selection::caret(5));

        state = Some((
            ctx.scope(),
            visible.clone(),
            font_size.clone(),
            editor.clone(),
        ));

        let setup_order = setup_order.clone();
        let observed_sizes = observed_sizes.clone();
        let handle = handle.clone();
        let editor_for_input = editor.clone();
        let child = Show::new(
            move || visible.read(),
            move || {
                let setup_order_1 = setup_order.clone();
                let setup_order_2 = setup_order.clone();
                let observed_sizes = observed_sizes.clone();
                let handle_1 = handle.clone();
                let handle_2 = handle.clone();
                let editor = editor_for_input.clone();
                let expected_text = editor.text();
                let font_size = font_size.clone();
                Box::new(
                    TextInput::new(editor)
                        .font_size(font_size)
                        .on_setup(move |ctx, text_view| {
                            setup_order_1.borrow_mut().push(1);
                            assert!(text_view.delegate().is_some());
                            assert!(!text_view.allowsUndo());
                            assert_eq!(text_view.string().to_string(), expected_text);
                            *handle_1.borrow_mut() = Some(text_view.clone());
                            let view = text_view.clone();
                            ctx.on_cleanup(move || {
                                // A cleanup callback can still reach the retained view.
                                // SAFETY: valid NSString on the main thread.
                                unsafe {
                                    view.insertText_replacementRange(
                                        &NSString::from_str("cleanup"),
                                        NSRange::new(NSNotFound as usize, 0),
                                    );
                                }
                            });
                            observe_frame(ctx, text_view, move |view| {
                                // Frame notifications can synchronously measure the parent Flex.
                                if let Some(parent) = unsafe { view.superview() }
                                    && let Some(flex) = parent.downcast_ref::<NSControl>()
                                {
                                    let _ = flex.sizeThatFits(flex.frame().size);
                                }
                                observed_sizes.borrow_mut().push(view.frame().size);
                            });
                        })
                        .on_setup(move |_ctx, text_view| {
                            setup_order_2.borrow_mut().push(2);
                            let prior = handle_2.borrow().clone().unwrap();
                            assert!(std::ptr::eq(&*prior, &**text_view));
                        })
                        .modifier(Modifier::new().min_height(80_usize)),
                )
            },
            || Box::new(()),
        );

        ctx.child(
            Flex::new(
                FlexProps {
                    direction: FlexDirection::Column,
                    ..Default::default()
                }
                .into_signal(),
            )
            .with_child(move |_| child),
        );
    });

    let (scope, visible, font_size, editor) = state.unwrap();
    let tick = || {
        scope.tick(&mut Context::from_waker(Waker::noop()));
        parent.layoutSubtreeIfNeeded();
    };
    let flex_view = parent
        .subviews()
        .objectAtIndex(0)
        .subviews()
        .objectAtIndex(0);
    let live_view = || {
        let view = handle.borrow().clone().unwrap();
        assert_eq!(flex_view.subviews().len(), 1);
        assert!(std::ptr::eq(
            &*view as &NSView,
            &*flex_view.subviews().objectAtIndex(0)
        ));
        view
    };

    tick();
    assert_eq!(*setup_order.borrow(), vec![1, 2]);
    let first = live_view();
    let first_delegate = first.delegate().expect("delegate installed");
    assert!(!observed_sizes.borrow().is_empty());
    assert_eq!(observed_sizes.borrow().last().unwrap().width.round(), 400.0);

    // Signal updates keep the exact same live NSTextView and delegate.
    font_size.update(20.0);
    tick();
    assert!(std::ptr::eq(&*first, &*live_view()));
    let delegate_after = first.delegate().expect("delegate preserved");
    assert!(std::ptr::eq(
        &*first_delegate as *const _ as *const AnyObject,
        &*delegate_after as *const _ as *const AnyObject
    ));

    // Geometry resize fires observer.
    observed_sizes.borrow_mut().clear();
    parent.setFrameSize(NSSize::new(280.0, 200.0));
    tick();
    assert_eq!(observed_sizes.borrow().last().unwrap().width.round(), 280.0);

    // Typing: rejected edit ('!') is blocked by edit filter.
    filter_calls.borrow_mut().clear();
    let rejected = NSString::from_str("!");
    // SAFETY: valid NSString on main thread.
    unsafe {
        first.insertText_replacementRange(&rejected, NSRange::new(NSNotFound as usize, 0));
    }
    tick();
    assert_eq!(editor.text(), "hello");
    assert_eq!(first.string().to_string(), "hello");
    assert_eq!(
        filter_calls.borrow().last(),
        Some(&(EditOrigin::User, "!".to_owned()))
    );

    // Typing: transformed edit ('x' -> 'X') applies replacement through filter.
    let replaced = NSString::from_str("x");
    // SAFETY: valid NSString on main thread.
    unsafe {
        first.insertText_replacementRange(&replaced, NSRange::new(NSNotFound as usize, 0));
    }
    tick();
    assert_eq!(editor.text(), "helloX");
    assert_eq!(first.string().to_string(), "helloX");

    // Selection: native setSelectedRange updates TextEditor selection via delegate.
    first.setSelectedRange(NSRange::new(1, 4));
    tick();
    assert_eq!(editor.selection().range(), 1..5);

    // App-driven edit: updates NSTextView and grows height -> observer fires.
    observed_sizes.borrow_mut().clear();
    editor.edit(Edit::new(
        0..editor.text().len(),
        "Line 1\nLine 2\nLine 3\nLine 4\nLine 5\nLine 6",
    ));
    tick();
    assert_eq!(
        first.string().to_string(),
        "Line 1\nLine 2\nLine 3\nLine 4\nLine 5\nLine 6"
    );
    assert!(
        observed_sizes
            .borrow()
            .last()
            .is_some_and(|size| size.height > 80.0),
        "expected multiline app edit to grow view height"
    );

    // IME composition: marked text accepted while composing, transformed on commit.
    let end_utf16 = utf16_len(&editor.text());
    first.setSelectedRange(NSRange::new(end_utf16, 0));
    tick();
    filter_calls.borrow_mut().clear();
    let marked = NSString::from_str("ax");
    // SAFETY: setting marked text on main thread.
    unsafe {
        first.setMarkedText_selectedRange_replacementRange(
            &marked,
            NSRange::new(2, 0),
            NSRange::new(NSNotFound as usize, 0),
        );
    }
    tick();
    assert!(first.hasMarkedText());
    assert!(editor.composition().is_some());
    assert!(
        filter_calls.borrow().is_empty(),
        "edit filter runs on composition commit, not during marked text"
    );
    let commit = NSString::from_str("ax");
    // SAFETY: committing marked text via NSTextInputClient::insertText:replacementRange:.
    unsafe {
        first.insertText_replacementRange(&commit, NSRange::new(NSNotFound as usize, 0));
    }
    tick();
    assert!(!first.hasMarkedText());
    assert!(editor.composition().is_none());
    assert!(editor.text().ends_with("aX"));
    assert_eq!(first.string().to_string(), editor.text());
    assert_eq!(
        filter_calls.borrow().last(),
        Some(&(EditOrigin::Composition, "ax".to_owned()))
    );

    // Teardown with retained old view: observer and delegate detach; stale
    // composition/edit calls on retained old view do not touch TextEditor.
    let text_before_unmount = editor.text();
    visible.update(false);
    tick();
    assert!(flex_view.subviews().is_empty());
    assert!(unsafe { first.superview() }.is_none());
    assert!(first.delegate().is_none());
    assert_eq!(editor.text(), text_before_unmount);

    observed_sizes.borrow_mut().clear();
    first.setFrameSize(NSSize::new(999.0, 777.0));
    assert!(observed_sizes.borrow().is_empty());

    let stale = NSString::from_str("stale");
    // SAFETY: retained old view after disposal.
    unsafe {
        first.insertText_replacementRange(&stale, NSRange::new(NSNotFound as usize, 0));
    }
    first.unmarkText();
    tick();
    assert_eq!(editor.text(), text_before_unmount);

    // Remount: fresh NSTextView gets on_setup and observer; retained old view stays inert.
    visible.update(true);
    tick();
    assert_eq!(*setup_order.borrow(), vec![1, 2, 1, 2]);
    let second = live_view();
    assert!(!std::ptr::eq(&*first, &*second));
    assert!(second.delegate().is_some());
    assert_eq!(second.string().to_string(), text_before_unmount);

    // Active composition on second must not be ended by unmarkText on retained first.
    let second_end = utf16_len(&editor.text());
    second.setSelectedRange(NSRange::new(second_end, 0));
    tick();
    let active_marked = NSString::from_str("地");
    // SAFETY: starting marked text on the remounted live view.
    unsafe {
        second.setMarkedText_selectedRange_replacementRange(
            &active_marked,
            NSRange::new(1, 0),
            NSRange::new(NSNotFound as usize, 0),
        );
    }
    tick();
    assert!(editor.composition().is_some());
    first.unmarkText();
    assert!(
        editor.composition().is_some(),
        "retained old view must not end active composition on the remounted editor"
    );
    second.unmarkText();
    tick();
    assert!(editor.composition().is_none());
    assert!(editor.text().ends_with("地"));

    observed_sizes.borrow_mut().clear();
    first.setFrameSize(NSSize::new(888.0, 666.0));
    assert!(observed_sizes.borrow().is_empty());

    parent.setFrameSize(NSSize::new(320.0, 200.0));
    tick();
    assert_eq!(observed_sizes.borrow().last().unwrap().width.round(), 320.0);

    // Unmounting during composition must apply the filter before the view goes away.
    // SAFETY: setting marked text on the main thread.
    unsafe {
        second.setMarkedText_selectedRange_replacementRange(
            &marked,
            NSRange::new(2, 0),
            NSRange::new(NSNotFound as usize, 0),
        );
    }
    assert!(editor.composition().is_some());
    drop(mounted);
    assert!(editor.composition().is_none());
    assert!(editor.text().ends_with("aX"));
    assert!(second.delegate().is_none());
    observed_sizes.borrow_mut().clear();
    second.setFrameSize(NSSize::new(111.0, 111.0));
    assert!(observed_sizes.borrow().is_empty());

    println!("AppKit TextInput customization checks passed");
}

#[cfg(not(target_os = "macos"))]
fn main() {}
