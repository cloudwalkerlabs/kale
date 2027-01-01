use std::cell::{Cell, RefCell};
use std::ptr::NonNull;
use std::rc::Rc;

use block2::RcBlock;
use kale::platform::appkit::{button, host_child, invalidate_layout, native_view, pane};
use kale::prelude::*;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSAutoresizingMaskOptions, NSButton, NSEventModifierFlags, NSSegmentStyle, NSSegmentedControl,
    NSSplitView, NSSplitViewDividerStyle, NSView, NSViewFrameDidChangeNotification,
};
use objc2_foundation::{
    MainThreadMarker, NSNotification, NSNotificationCenter, NSPoint, NSRect, NSSize, NSString,
};

use crate::state::{Folder, MailState};
use crate::views::{list_pane, reader_pane};

const SIDEBAR_WIDTH: f64 = 340.0;

#[derive(Clone, Debug, PartialEq, Eq)]
struct FolderSegmentState {
    selected: isize,
    inbox_count: usize,
    archive_count: usize,
}

const PROP_FOLDER_SEGMENTS: kale::Prop<(), Retained<NSSegmentedControl>, FolderSegmentState> =
    kale::Prop::new(|control, state| {
        control.setLabel_forSegment(
            &NSString::from_str(&format!("Inbox ({})", state.inbox_count)),
            0,
        );
        control.setLabel_forSegment(
            &NSString::from_str(&format!("Archive ({})", state.archive_count)),
            1,
        );
        if control.selectedSegment() != state.selected {
            control.setSelectedSegment(state.selected);
        }
        invalidate_layout(control);
    });

const PROP_ARCHIVE_SHORTCUT: kale::Prop<(), Retained<NSButton>, bool> =
    kale::Prop::new(|button, enabled| {
        button.setKeyEquivalentModifierMask(NSEventModifierFlags::Command);
        button.setKeyEquivalent(&NSString::from_str(if enabled { "e" } else { "" }));
    });

thread_local! {
    static FRAME_OBSERVER_HITS: Cell<usize> = const { Cell::new(0) };
    static LAST_ARCHIVE_BUTTON: RefCell<Option<Retained<NSButton>>> = const { RefCell::new(None) };
    static LAST_SEGMENTED: RefCell<Option<Retained<NSSegmentedControl>>> = const { RefCell::new(None) };
}

/// Hosts the exact shared `list_pane` and `reader_pane` inside a native macOS
/// `NSSplitView` using `#166`'s `kale::platform::appkit::native_view`.
pub fn root_screen(ctx: &mut SetupContext, state: MailState) {
    let split = native_view(move |ctx| {
        let mtm = MainThreadMarker::new().expect("AppKit host must run on the main thread");
        let split_view = NSSplitView::initWithFrame(
            mtm.alloc(),
            NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(960.0, 620.0)),
        );
        split_view.setVertical(true);
        split_view.setDividerStyle(NSSplitViewDividerStyle::Thin);
        split_view.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );

        let folder_bar: Box<dyn Fn(&MailState) -> BoxedComponent> =
            Box::new(|s| Box::new(native_folder_control(s.clone())));
        let list_host = host_child(ctx, pane(list_pane(state.clone(), false, Some(folder_bar))));
        let reader_host = host_child(ctx, pane(reader_pane(state)));

        let left_pane = list_host.view().unwrap();
        let right_pane = reader_host.view().unwrap();
        left_pane.setFrameSize(NSSize::new(SIDEBAR_WIDTH, 620.0));
        right_pane.setFrameSize(NSSize::new(960.0 - SIDEBAR_WIDTH - 1.0, 620.0));

        split_view.addArrangedSubview(&left_pane);
        split_view.addArrangedSubview(&right_pane);
        split_view.setHoldingPriority_forSubviewAtIndex(260.0, 0);
        split_view.setHoldingPriority_forSubviewAtIndex(249.0, 1);
        split_view.adjustSubviews();
        split_view.setPosition_ofDividerAtIndex(SIDEBAR_WIDTH, 0);

        let split_for_cleanup = split_view.clone();
        let left_for_cleanup = left_pane.clone();
        let right_for_cleanup = right_pane.clone();
        ctx.on_cleanup(move || {
            split_for_cleanup.removeArrangedSubview(&left_for_cleanup);
            split_for_cleanup.removeArrangedSubview(&right_for_cleanup);
            left_for_cleanup.removeFromSuperview();
            right_for_cleanup.removeFromSuperview();
            // Explicitly dispose hosted Kale subtrees so all child bindings,
            // targets, and observers are released on unmount.
            drop(list_host);
            drop(reader_host);
        });

        split_view
    });

    ctx.child(split);
}

/// Native macOS `NSSegmentedControl` mounted via `#166`'s `native_view` inside
/// the shared `list_pane` header.
fn native_folder_control(state: MailState) -> impl Component {
    let segment_state = {
        let state = state.clone();
        move || FolderSegmentState {
            selected: match state.folder.read() {
                Folder::Inbox => 0,
                Folder::Archive => 1,
            },
            inbox_count: state.folder_count(Folder::Inbox),
            archive_count: state.folder_count(Folder::Archive),
        }
    };

    native_view(move |ctx| {
        let mtm = MainThreadMarker::new().expect("AppKit control must run on the main thread");
        let control = NSSegmentedControl::initWithFrame(
            mtm.alloc(),
            NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(260.0, 28.0)),
        );
        control.setSegmentCount(2);
        control.setSegmentStyle(NSSegmentStyle::Rounded);
        control.setSelectedSegment(0);

        let control_for_action = control.clone();
        let state_for_action = state.clone();
        button::on_action(ctx, &control, move || {
            let folder = match control_for_action.selectedSegment() {
                1 => Folder::Archive,
                _ => Folder::Inbox,
            };
            state_for_action.switch_folder(folder);
        });

        LAST_SEGMENTED.with(|slot| *slot.borrow_mut() = Some(control.clone()));
        ctx.on_cleanup(|| {
            LAST_SEGMENTED.with(|slot| *slot.borrow_mut() = None);
        });
        control
    })
    .bind(PROP_FOLDER_SEGMENTS, segment_state)
    .modifier(Modifier::new().height(28_usize))
}

/// Customizes the shared `Archive` `Button` through its typed `NSButton`
/// handle (`#170`): binds `⌘E` reactively and installs a component-scoped
/// `NSNotificationCenter` observer cleaned up on unmount.
pub fn customize_archive_button(button: Button, state: &MailState) -> Button {
    let shortcut = state.shortcut_enabled.clone();
    button
        .bind(PROP_ARCHIVE_SHORTCUT, shortcut)
        .on_setup(|ctx, button| {
            let center = NSNotificationCenter::defaultCenter();
            let callback = RcBlock::new(|_: NonNull<NSNotification>| {
                FRAME_OBSERVER_HITS.with(|hits| hits.set(hits.get() + 1));
            });
            button.setPostsFrameChangedNotifications(true);
            // SAFETY: AppKit posts view frame notifications on the main thread;
            // the observer token is removed on the same thread during cleanup.
            let observer = unsafe {
                center.addObserverForName_object_queue_usingBlock(
                    Some(NSViewFrameDidChangeNotification),
                    Some(button.as_ref()),
                    None,
                    &callback,
                )
            };
            LAST_ARCHIVE_BUTTON.with(|slot| *slot.borrow_mut() = Some(button.clone()));
            ctx.on_cleanup(move || unsafe {
                center.removeObserver(observer.as_ref());
                LAST_ARCHIVE_BUTTON.with(|slot| *slot.borrow_mut() = None);
            });
        })
}

/// Optional AppKit-only toolbar control to toggle the native `⌘E` key
/// equivalent on the live Archive `NSButton`.
pub fn reader_toolbar_extra(state: &MailState) -> Option<BoxedComponent> {
    let shortcut = state.shortcut_enabled.clone();
    let label = {
        let shortcut = shortcut.clone();
        move || {
            if shortcut.read() {
                "⌘E Shortcut: On".to_string()
            } else {
                "⌘E Shortcut: Off".to_string()
            }
        }
    };
    Some(Box::new(
        Button::new(label, move || shortcut.update(!shortcut.read()))
            .modifier(Modifier::new().height(34_usize)),
    ))
}

/// Headless AppKit integration check (`cargo run -p mail-demo -- --check`).
///
/// Mounts the adapted AppKit split-view screen inside a real `NSView`,
/// exercises native interactions -> shared state, reactive signals -> native
/// controls, and verifies full handler/observer cleanup across `Show` unmount
/// and remount.
pub fn check() {
    use kale::platform::appkit::mount_view;
    use objc2_app_kit::{NSApplication, NSBackingStoreType, NSWindow, NSWindowStyleMask};
    use std::task::{Context, Waker};

    let mtm = MainThreadMarker::new().unwrap();
    let _app = NSApplication::sharedApplication(mtm);
    let parent = NSView::initWithFrame(
        mtm.alloc(),
        NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(960.0, 620.0)),
    );

    let window = unsafe {
        NSWindow::initWithContentRect_styleMask_backing_defer(
            mtm.alloc(),
            parent.frame(),
            NSWindowStyleMask::Titled,
            NSBackingStoreType::Buffered,
            false,
        )
    };
    window.setContentView(Some(&parent));

    check_host_child(&parent);
    check_pane_context();

    let captured: Rc<RefCell<Option<(kale::core::ReactiveScope, StoredSignal<bool>, MailState)>>> =
        Rc::new(RefCell::new(None));
    let captured_setup = captured.clone();

    let mounted = mount_view(&parent, move |ctx| {
        ctx.set_static_context(&super::HOST_LABEL, "AppKit Split");
        let visible = ctx.create_signal(true);
        let state = MailState::new(ctx);
        *captured_setup.borrow_mut() = Some((ctx.scope(), visible.clone(), state.clone()));

        let state_for_show = state.clone();
        ctx.child(ThemeProvider::new(
            Theme::default().into_signal(),
            move |_| {
                Show::new(
                    move || visible.read(),
                    move || {
                        let state = state_for_show.clone();
                        Box::new(move |ctx: &mut SetupContext| {
                            root_screen(ctx, state);
                        })
                    },
                    || Box::new(()),
                )
            },
        ));
    });

    let (scope, visible, state) = captured.borrow().clone().unwrap();
    let tick = || {
        flush_layout();
        scope.tick(&mut Context::from_waker(Waker::noop()));
        parent.layoutSubtreeIfNeeded();
    };
    tick();

    // 1. Verify live NSSplitView, NSSegmentedControl, and customized NSButton exist.
    let mount_host = parent.subviews().objectAtIndex(0);
    let split = mount_host
        .subviews()
        .objectAtIndex(0)
        .downcast::<NSSplitView>()
        .expect("root child should be an NSSplitView");
    assert_eq!(split.arrangedSubviews().len(), 2);
    let left_pane = split.arrangedSubviews().objectAtIndex(0);
    let right_pane = split.arrangedSubviews().objectAtIndex(1);
    assert!(left_pane.frame().size.width > 0.0);
    assert!(right_pane.frame().size.width > 0.0);
    let left_child = left_pane.subviews().objectAtIndex(0);
    let right_child = right_pane.subviews().objectAtIndex(0);
    assert!(
        (left_child.frame().size.height - 620.0).abs() < 2.0,
        "left hosted view should fill split pane height, got {}",
        left_child.frame().size.height
    );
    assert!(
        (right_child.frame().size.height - 620.0).abs() < 2.0,
        "right hosted view should fill split pane height, got {}",
        right_child.frame().size.height
    );

    // Keep the collection and reader mounted while both panes cross breakpoints.
    window.setContentSize(NSSize::new(960.0, 320.0));
    tick();
    tick();
    state.list_state.scroll_to(4, ScrollAlign::End, false);
    for _ in 0..8 {
        tick();
    }
    let selection = state.selected_id.read();
    let message = state.selected_message().unwrap();
    assert!(state.list_state.scroll_offset().read() > 0.0);
    for position in [280.0, 600.0, SIDEBAR_WIDTH] {
        split.setPosition_ofDividerAtIndex(position, 0);
        parent.layoutSubtreeIfNeeded();
        tick();
        assert!(
            (left_pane.frame().size.width - position).abs() < 2.0,
            "requested {position}, got {:?} {:?}",
            left_pane.frame(),
            right_pane.frame()
        );
        assert_eq!(state.selected_id.read(), selection);
        for _ in 0..4 {
            tick();
        }
        assert!(state.list_state.scroll_offset().read() > 0.0);
        assert_eq!(has_label(&left_pane, message.preview), position >= 320.0);
        assert_eq!(
            has_label(&right_pane, message.email),
            right_pane.frame().size.width >= 440.0
        );
        assert_eq!(left_pane.subviews().objectAtIndex(0), left_child);
        assert_eq!(right_pane.subviews().objectAtIndex(0), right_child);
    }

    window.setContentSize(NSSize::new(960.0, 620.0));
    tick();
    let segmented = LAST_SEGMENTED
        .with(|s| s.borrow().clone())
        .expect("native NSSegmentedControl mounted");
    assert_eq!(segmented.selectedSegment(), 0);
    assert_eq!(
        segmented.labelForSegment(0).unwrap().to_string(),
        "Inbox (5)"
    );
    assert_eq!(
        segmented.labelForSegment(1).unwrap().to_string(),
        "Archive (2)"
    );

    let archive_btn = LAST_ARCHIVE_BUTTON
        .with(|b| b.borrow().clone())
        .expect("customized Archive NSButton mounted");
    assert_eq!(archive_btn.title().to_string(), "Archive");
    assert_eq!(archive_btn.keyEquivalent().to_string(), "e");
    assert_eq!(
        archive_btn.keyEquivalentModifierMask(),
        NSEventModifierFlags::Command
    );
    assert!(archive_btn.bezelColor().is_some());

    // 2. Verify signal updates reach both native controls.
    state.shortcut_enabled.update(false);
    tick();
    assert!(archive_btn.keyEquivalent().is_empty());
    state.shortcut_enabled.update(true);
    tick();
    assert_eq!(archive_btn.keyEquivalent().to_string(), "e");

    state.switch_folder(Folder::Archive);
    tick();
    assert_eq!(segmented.selectedSegment(), 1);
    assert_eq!(archive_btn.title().to_string(), "Move to Inbox");

    // 3. Verify native control interactions update shared state and reflect back.
    segmented.setSelectedSegment(0);
    // SAFETY: Kale installed ActionTarget on the live NSSegmentedControl.
    unsafe {
        let _: bool = segmented.sendAction_to(segmented.action(), segmented.target().as_deref());
    }
    tick();
    assert_eq!(state.folder.read(), Folder::Inbox);
    assert_eq!(archive_btn.title().to_string(), "Archive");

    // SAFETY: Kale installed the click handler on the live Archive NSButton.
    unsafe { archive_btn.performClick(None) };
    tick();
    assert_eq!(state.archived_actions.read(), 1);
    assert_eq!(state.folder_count(Folder::Inbox), 4);
    assert_eq!(state.folder_count(Folder::Archive), 3);
    assert_eq!(
        segmented.labelForSegment(0).unwrap().to_string(),
        "Inbox (4)"
    );
    assert_eq!(
        segmented.labelForSegment(1).unwrap().to_string(),
        "Archive (3)"
    );
    assert_eq!(archive_btn.title().to_string(), "Archive (1)");

    // Verify frame observer is live before unmount.
    FRAME_OBSERVER_HITS.with(|h| h.set(0));
    let mut origin = archive_btn.frame().origin;
    origin.x += 2.0;
    archive_btn.setFrameOrigin(origin);
    assert_eq!(FRAME_OBSERVER_HITS.with(|h| h.get()), 1);

    // 4. Unmount via Show: all targets and observers must be released.
    // Dispose before the run loop delivers the pending pane resize.
    split.setPosition_ofDividerAtIndex(290.0, 0);
    visible.update(false);
    scope.tick(&mut Context::from_waker(Waker::noop()));
    tick();
    assert!(mount_host.subviews().is_empty());
    assert!(archive_btn.target().is_none());
    assert!(archive_btn.action().is_none());
    assert!(segmented.target().is_none());
    assert!(segmented.action().is_none());

    // Retained old controls must not fire stale handlers or observers.
    FRAME_OBSERVER_HITS.with(|h| h.set(0));
    origin.x += 2.0;
    archive_btn.setFrameOrigin(origin);
    assert_eq!(FRAME_OBSERVER_HITS.with(|h| h.get()), 0);
    unsafe { archive_btn.performClick(None) };
    tick();
    assert_eq!(state.archived_actions.read(), 1);

    // 5. Remount via Show: state is preserved and only one handler is live.
    visible.update(true);
    tick();
    let remounted_btn = LAST_ARCHIVE_BUTTON
        .with(|b| b.borrow().clone())
        .expect("remounted Archive NSButton");
    assert!(!std::ptr::eq(&*archive_btn, &*remounted_btn));
    assert_eq!(remounted_btn.title().to_string(), "Archive (1)");
    assert_eq!(remounted_btn.keyEquivalent().to_string(), "e");
    unsafe { remounted_btn.performClick(None) };
    tick();
    assert_eq!(state.archived_actions.read(), 2);

    drop(mounted);
    assert!(remounted_btn.target().is_none());
    println!(
        "AppKit mail-demo split-view, native control, button customization, and cleanup checks passed"
    );
}

fn has_label(view: &NSView, text: &str) -> bool {
    if let Some(label) = view.downcast_ref::<objc2_app_kit::NSTextField>() {
        return label.stringValue().to_string().contains(text);
    }
    view.subviews().iter().any(|child| has_label(&child, text))
}

fn flush_layout() {
    objc2_foundation::NSRunLoop::currentRunLoop().runUntilDate(
        &objc2_foundation::NSDate::dateWithTimeIntervalSinceNow(0.001),
    );
}

fn check_host_child(container: &NSView) {
    use std::task::{Context, Waker};

    static TITLE: kale::core::ContextKey<String> = kale::core::ContextKey::new();
    let scope = kale::core::ReactiveScope::new();
    let parent = SetupContext::new_root(&scope);
    let title = parent.provide_context(&TITLE, "First".to_owned());
    let clicks = Rc::new(Cell::new(0));
    let mount = || {
        let clicks = clicks.clone();
        let child = host_child(&parent, move |ctx: &mut SetupContext| {
            let title = ctx.use_context(&TITLE).unwrap();
            ctx.child(Button::new(title, move || clicks.set(clicks.get() + 1)));
        });
        let button = child.view().unwrap().downcast::<NSButton>().unwrap();
        container.addSubview(&button);
        (child, button)
    };

    let (child, old) = mount();
    title.update("Updated");
    scope.tick(&mut Context::from_waker(Waker::noop()));
    assert_eq!(old.title().to_string(), "Updated");
    old.removeFromSuperview();
    drop(child);
    assert!(old.target().is_none());
    assert!(old.action().is_none());
    unsafe { old.performClick(None) };
    assert_eq!(clicks.get(), 0);

    let (child, current) = mount();
    title.update("Remounted");
    scope.tick(&mut Context::from_waker(Waker::noop()));
    assert_eq!(old.title().to_string(), "Updated");
    assert_eq!(current.title().to_string(), "Remounted");
    unsafe { old.performClick(None) };
    unsafe { current.performClick(None) };
    assert_eq!(clicks.get(), 1);

    // Parent disposal clears the child's registry before parent cleanup runs.
    let cleaned = Rc::new(Cell::new(false));
    let cleaned_flag = cleaned.clone();
    let retained = current.clone();
    parent.on_cleanup(move || {
        assert!(child.view().is_none());
        retained.removeFromSuperview();
        drop(child);
        cleaned_flag.set(true);
    });
    scope.dispose_component(parent.component_id());
    assert!(cleaned.get());
    assert!(unsafe { current.superview() }.is_none());
    assert!(current.target().is_none());
    assert!(current.action().is_none());
    title.update("After parent disposal");
    scope.tick(&mut Context::from_waker(Waker::noop()));
    assert_eq!(current.title().to_string(), "Remounted");
    unsafe { current.performClick(None) };
    assert_eq!(clicks.get(), 1);
}

fn check_pane_context() {
    let scope = kale::core::ReactiveScope::new();
    let parent = SetupContext::new_root(&scope);
    let window = parent.provide_context(&CONTENT_BOUNDS, ContentBounds::new(960.0, 620.0));
    let insets = WindowInsets {
        safe_area: EdgeInsets::all(12),
        ..Default::default()
    };
    parent.set_static_context(&WINDOW_INSETS, insets);
    parent.set_static_context(&CONTENT_INSETS, insets);
    let inherited = host_child(&parent, {
        let window = window.clone();
        move |ctx: &mut SetupContext| {
            assert_eq!(
                ctx.use_context(&CONTENT_BOUNDS).unwrap().read(),
                window.read()
            );
            assert_eq!(ctx.use_context(&CONTENT_INSETS).unwrap().read(), insets);
            assert_eq!(ctx.use_context(&WINDOW_INSETS).unwrap().read(), insets);
            ctx.child(Label::new("Inherited"));
        }
    });
    assert!(inherited.view().is_some());
    drop(inherited);

    let captured = Rc::new(RefCell::new(None));
    let output = captured.clone();
    let pane = host_child(
        &parent,
        pane(move |ctx: &mut SetupContext| {
            assert_eq!(ctx.use_context(&WINDOW_INSETS).unwrap().read(), insets);
            assert_eq!(
                ctx.use_context(&CONTENT_INSETS).unwrap().read(),
                WindowInsets::default()
            );
            *output.borrow_mut() = ctx.use_context(&CONTENT_BOUNDS);
        }),
    );
    let bounds = captured.take().unwrap();
    let view = pane.view().unwrap();
    // A transient nonempty size collapsed back to zero before flush must not publish.
    view.setFrameSize(NSSize::new(480.0, 620.0));
    view.setFrameSize(NSSize::new(0.0, 620.0));
    flush_layout();
    assert_eq!(bounds.read(), ContentBounds::ZERO);

    view.setFrameSize(NSSize::new(480.0, 620.0));
    view.setFrameSize(NSSize::new(280.0, 620.0));
    assert_eq!(bounds.read(), ContentBounds::ZERO);
    flush_layout();
    assert_eq!(bounds.read(), ContentBounds::new(280.0, 620.0));
    assert_eq!(window.read(), ContentBounds::new(960.0, 620.0));
    view.setFrameSize(NSSize::new(600.0, 620.0));
    drop(pane);
    flush_layout();
    assert_eq!(bounds.read(), ContentBounds::new(280.0, 620.0));
    // Resizing a still-retained view after disposal must not re-arm publication.
    view.setFrameSize(NSSize::new(720.0, 620.0));
    flush_layout();
    assert_eq!(bounds.read(), ContentBounds::new(280.0, 620.0));
}
