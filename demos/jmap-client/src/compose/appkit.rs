//! AppKit-only geometry observer for the JMAP compose `TextInput`.
//!
//! Keeps all `objc2` / `NSNotificationCenter` code local to this adaptation
//! while reusing the shared `TextEditor`, `Compose` draft model, and
//! `compose_accessory` in [`super`].

use block2::RcBlock;
use kale::prelude::*;
use objc2::rc::Retained;
use objc2_app_kit::{NSTextView, NSViewFrameDidChangeNotification};
use objc2_foundation::{NSNotification, NSNotificationCenter};
use std::ptr::NonNull;

use super::EditorGeometry;

pub(super) fn observe_editor_geometry(
    input: TextInput,
    geometry: StoredSignal<Option<EditorGeometry>>,
) -> TextInput {
    input.on_setup(move |ctx, text_view| {
        observe_geometry(ctx, text_view, move |size| {
            geometry.update_if_changes(Some(size));
        });
    })
}

fn observe_geometry(
    ctx: &SetupContext,
    text_view: &Retained<NSTextView>,
    on_change: impl Fn(EditorGeometry) + 'static,
) {
    let publish = move |view: &NSTextView| {
        let size = view.frame().size;
        if size.width > 0.0 || size.height > 0.0 {
            on_change(EditorGeometry {
                width: size.width.round().max(0.0) as u32,
                height: size.height.round().max(0.0) as u32,
            });
        }
    };
    publish(text_view);

    text_view.setPostsFrameChangedNotifications(true);
    let center = NSNotificationCenter::defaultCenter();
    let callback = RcBlock::new(move |notification: NonNull<NSNotification>| {
        // SAFETY: AppKit delivers a valid NSNotification pointer on the main thread.
        let notification = unsafe { notification.as_ref() };
        if let Some(object) = notification.object()
            && let Ok(view) = object.downcast::<NSTextView>()
        {
            publish(&view);
        }
    });
    // SAFETY: AppKit posts `NSViewFrameDidChangeNotification` on the main
    // thread for this view. `on_cleanup` removes the observer on that same
    // thread before the view can outlive the component.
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

pub(crate) fn check() {
    use kale::platform::appkit::mount_view;
    use objc2::runtime::AnyObject;
    use objc2_app_kit::{NSApplication, NSTextInputClient, NSView};
    use objc2_foundation::{MainThreadMarker, NSNotFound, NSRange, NSSize, NSString};
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;
    use std::task::{Context, Waker};

    use super::{Compose, Format, build_editor_input, compose_accessory};

    fn utf16_len(s: &str) -> usize {
        s.encode_utf16().count()
    }

    let mtm = MainThreadMarker::new().expect("must run on the main thread");
    let _app = NSApplication::sharedApplication(mtm);
    let parent = NSView::new(mtm);
    parent.setFrameSize(NSSize::new(640.0, 480.0));

    let setup_order = Rc::new(RefCell::new(Vec::new()));
    let observer_hits = Rc::new(Cell::new(0usize));
    let handle: Rc<RefCell<Option<Retained<NSTextView>>>> = Rc::new(RefCell::new(None));
    let mut state = None;

    let mounted = mount_view(&parent, |ctx| {
        let visible = ctx.create_signal(true);
        let compose = Compose::new(ctx);
        let geometry = ctx.create_signal(None);
        state = Some((
            ctx.scope(),
            visible.clone(),
            compose.clone(),
            geometry.clone(),
        ));

        let setup_order = setup_order.clone();
        let observer_hits = observer_hits.clone();
        let handle = handle.clone();
        let compose_for_editor = compose.clone();
        let geometry_for_editor = geometry.clone();
        let child = Show::new(
            move || visible.read(),
            move || {
                let setup_order_1 = setup_order.clone();
                let setup_order_2 = setup_order.clone();
                let observer_hits = observer_hits.clone();
                let handle_1 = handle.clone();
                let handle_2 = handle.clone();
                let compose = compose_for_editor.clone();
                let geometry = geometry_for_editor.clone();
                let expected_text = compose.editor.text();
                let expected_selection = compose.editor.selection().range();
                Box::new(
                    build_editor_input(&compose, geometry)
                        .on_setup(move |ctx, text_view| {
                            setup_order_1.borrow_mut().push(1);
                            assert!(
                                text_view.delegate().is_some(),
                                "Kale delegate must already be installed when on_setup runs"
                            );
                            assert!(!text_view.allowsUndo());
                            assert_eq!(text_view.string().to_string(), expected_text);
                            let expected_utf16_start =
                                utf16_len(&expected_text[..expected_selection.start]);
                            let expected_utf16_len =
                                utf16_len(&expected_text[expected_selection.clone()]);
                            assert_eq!(
                                text_view.selectedRange(),
                                NSRange::new(expected_utf16_start, expected_utf16_len)
                            );
                            *handle_1.borrow_mut() = Some(text_view.clone());
                            observe_geometry(ctx, text_view, move |_| {
                                observer_hits.set(observer_hits.get() + 1);
                            });
                        })
                        .on_setup(move |_ctx, text_view| {
                            setup_order_2.borrow_mut().push(2);
                            let prior = handle_2.borrow().clone().unwrap();
                            assert!(std::ptr::eq(&*prior, &**text_view));
                        }),
                )
            },
            || Box::new(()),
        );
        ctx.child(ThemeProvider::new(
            Theme::default().into_signal(),
            move |_| {
                Flex::new(
                    FlexProps {
                        direction: FlexDirection::Column,
                        align_items: AlignItems::Stretch,
                        gap: FlexUnit::Absolute(12),
                        ..Default::default()
                    }
                    .into_signal(),
                )
                .with_child(move |_| child)
                .with_child(move |_| compose_accessory(compose, geometry))
            },
        ));
    });

    let (scope, visible, compose, geometry) = state.unwrap();
    let tick = || {
        scope.tick(&mut Context::from_waker(Waker::noop()));
        parent.layoutSubtreeIfNeeded();
        // Run a second tick so geometry-driven accessory labels update.
        scope.tick(&mut Context::from_waker(Waker::noop()));
        parent.layoutSubtreeIfNeeded();
    };
    let column_view = parent
        .subviews()
        .objectAtIndex(0)
        .subviews()
        .objectAtIndex(0);
    let live_editor = || {
        let view = handle.borrow().clone().unwrap();
        assert_eq!(column_view.subviews().len(), 2);
        assert!(std::ptr::eq(
            &*view as &NSView,
            &*column_view.subviews().objectAtIndex(0)
        ));
        view
    };

    tick();
    assert_eq!(*setup_order.borrow(), vec![1, 2]);
    let first = live_editor();
    let first_delegate = first.delegate().expect("delegate installed");
    let initial_geometry = geometry.read().expect("geometry observed after layout");
    assert_eq!(initial_geometry.width, 640);
    assert!(initial_geometry.height >= 200);
    assert_eq!(initial_geometry.layout_band(), "Standard");

    // Signal updates (formatting toggles) must target the exact same live
    // NSTextView and keep Kale's delegate intact.
    compose.toggle(Format::Italic);
    compose.toggle(Format::Bold);
    tick();
    assert!(std::ptr::eq(&*first, &*live_editor()));
    let delegate_after_signals = first.delegate().expect("delegate preserved");
    assert!(std::ptr::eq(
        &*first_delegate as *const _ as *const AnyObject,
        &*delegate_after_signals as *const _ as *const AnyObject
    ));

    // Resize narrower -> observer fires and switches accessory band to Compact.
    observer_hits.set(0);
    parent.setFrameSize(NSSize::new(420.0, 480.0));
    tick();
    assert!(observer_hits.get() >= 1);
    let compact = geometry.read().expect("compact geometry");
    assert_eq!(compact.width, 420);
    assert_eq!(compact.layout_band(), "Compact");

    // Resize back to standard width.
    parent.setFrameSize(NSSize::new(640.0, 480.0));
    tick();
    assert_eq!(geometry.read().unwrap().width, 640);

    // 1. Native typing via NSTextInputClient -> flows through delegate + edit filter.
    let undo_before = compose.undo.read().len();
    let caret_utf16 = utf16_len(&compose.editor.text()[..compose.editor.selection().range().end]);
    first.setSelectedRange(NSRange::new(caret_utf16, 0));
    tick();
    let typed = NSString::from_str(" — reviewed");
    // SAFETY: `typed` is an NSString; replacementRange at NotFound inserts at selection.
    unsafe {
        first.insertText_replacementRange(&typed, NSRange::new(NSNotFound as usize, 0));
    }
    tick();
    assert!(compose.editor.text().contains(" — reviewed"));
    assert!(compose.draft.read().content.text().contains(" — reviewed"));
    assert_eq!(compose.undo.read().len(), undo_before + 1);

    // 2. Native selection via setSelectedRange -> flows through willChangeSelection.
    let photo_byte = compose.editor.text().find("photo credits").unwrap();
    let photo_utf16_start = utf16_len(&compose.editor.text()[..photo_byte]);
    let photo_utf16_len = utf16_len("photo credits");
    first.setSelectedRange(NSRange::new(photo_utf16_start, photo_utf16_len));
    tick();
    assert_eq!(
        compose.editor.selection().range(),
        photo_byte..photo_byte + "photo credits".len()
    );
    assert_eq!(compose.draft.read().format_state(Format::Underline), "On");

    // 3. App-driven edits: Undo + multiline insertion -> syncs into view and grows height.
    assert!(compose.restore(&compose.undo, &compose.redo));
    tick();
    assert!(!first.string().to_string().contains(" — reviewed"));

    observer_hits.set(0);
    let end = compose.editor.text().len();
    compose.apply_app_edit(Edit::insert(
        end,
        "\n\nLine 1\nLine 2\nLine 3\nLine 4\nLine 5\nLine 6\nLine 7\nLine 8\nLine 9\nLine 10",
    ));
    tick();
    assert!(first.string().to_string().contains("Line 10"));
    assert!(observer_hits.get() >= 1);
    let expanded = geometry.read().expect("expanded geometry");
    assert!(
        expanded.height > 200,
        "multiline edit should grow editor beyond min height 200pt, got {}",
        expanded.height
    );
    assert_eq!(expanded.layout_band(), "Expanded");

    // 4. IME composition via setMarkedText + unmarkText -> stays out of draft until commit.
    let draft_before_ime = compose.draft.read();
    let undo_before_ime = compose.undo.read().len();
    let ime_utf16 = utf16_len(&compose.editor.text());
    first.setSelectedRange(NSRange::new(ime_utf16, 0));
    tick();
    let marked_1 = NSString::from_str("地");
    // SAFETY: `marked_1` is an NSString, selected range is caret at end of marked text.
    unsafe {
        first.setMarkedText_selectedRange_replacementRange(
            &marked_1,
            NSRange::new(1, 0),
            NSRange::new(NSNotFound as usize, 0),
        );
    }
    tick();
    assert!(first.hasMarkedText());
    assert!(compose.editor.composition().is_some());
    assert_eq!(compose.draft.read().content, draft_before_ime.content);
    assert_eq!(compose.undo.read().len(), undo_before_ime);

    let marked_2 = NSString::from_str("地図");
    // SAFETY: updating active marked text on the main thread.
    unsafe {
        first.setMarkedText_selectedRange_replacementRange(
            &marked_2,
            NSRange::new(2, 0),
            NSRange::new(NSNotFound as usize, 0),
        );
    }
    first.unmarkText();
    tick();
    assert!(!first.hasMarkedText());
    assert!(compose.editor.composition().is_none());
    assert!(compose.editor.text().ends_with("地図"));
    assert!(compose.draft.read().content.text().ends_with("地図"));
    assert_eq!(compose.undo.read().len(), undo_before_ime + 1);

    // 5. Teardown with retained old view: observer & delegate must detach cleanly.
    let text_before_unmount = compose.editor.text();
    let geometry_before_unmount = geometry.read();
    visible.update(false);
    tick();
    assert_eq!(column_view.subviews().len(), 1);
    assert!(unsafe { first.superview() }.is_none());
    assert!(first.delegate().is_none());

    observer_hits.set(0);
    first.setFrameSize(NSSize::new(999.0, 777.0));
    let stale_text = NSString::from_str("stale");
    // SAFETY: exercising a retained old view after unmount must not reach TextEditor.
    unsafe {
        first.insertText_replacementRange(&stale_text, NSRange::new(NSNotFound as usize, 0));
    }
    first.unmarkText();
    tick();
    assert_eq!(observer_hits.get(), 0);
    assert_eq!(geometry.read(), geometry_before_unmount);
    assert_eq!(compose.editor.text(), text_before_unmount);

    // 6. Remount: fresh NSTextView receives on_setup, observer, and live editing.
    visible.update(true);
    tick();
    assert_eq!(*setup_order.borrow(), vec![1, 2, 1, 2]);
    let second = live_editor();
    assert!(!std::ptr::eq(&*first, &*second));
    assert!(second.delegate().is_some());
    assert_eq!(second.string().to_string(), text_before_unmount);

    observer_hits.set(0);
    first.setFrameSize(NSSize::new(888.0, 666.0));
    assert_eq!(observer_hits.get(), 0);

    parent.setFrameSize(NSSize::new(460.0, 480.0));
    tick();
    assert!(observer_hits.get() >= 1);
    assert_eq!(geometry.read().unwrap().width, 460);

    let after_remount = NSString::from_str("!");
    let remount_end = utf16_len(&compose.editor.text());
    second.setSelectedRange(NSRange::new(remount_end, 0));
    tick();
    // SAFETY: typing into the remounted live NSTextView.
    unsafe {
        second.insertText_replacementRange(&after_remount, NSRange::new(NSNotFound as usize, 0));
    }
    tick();
    assert!(compose.editor.text().ends_with('!'));
    assert!(compose.draft.read().content.text().ends_with('!'));

    // 7. Full teardown on drop(mounted): observer and delegate detach from second view too.
    drop(mounted);
    assert!(second.delegate().is_none());
    observer_hits.set(0);
    second.setFrameSize(NSSize::new(333.0, 222.0));
    assert_eq!(observer_hits.get(), 0);

    println!("AppKit JMAP compose TextInput customization checks passed");
}
