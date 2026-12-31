use std::cell::{Cell, RefCell};
use std::ptr::NonNull;
use std::rc::Rc;

use block2::RcBlock;
use kale::platform::appkit::{button, invalidate_layout, native_view};
use kale::prelude::*;
use kale::widgets::HostedView;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSAutoresizingMaskOptions, NSButton, NSEventModifierFlags, NSLayoutConstraint, NSSegmentStyle,
    NSSegmentedControl, NSSplitView, NSSplitViewDividerStyle, NSView,
    NSViewFrameDidChangeNotification,
};
use objc2_foundation::{
    MainThreadMarker, NSArray, NSNotification, NSNotificationCenter, NSPoint, NSRect, NSSize,
    NSString,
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

        let registry_key = <DefaultPlatform as Platform>::native_view_registry_key();
        let scope = ctx.scope();
        let parent = ctx.component_id();

        let state_for_list = state.clone();
        let list_host = HostedView::new(&scope, parent, registry_key, move |child_ctx| {
            let folder_bar: Box<dyn Fn(&MailState) -> BoxedComponent> =
                Box::new(|s| Box::new(native_folder_control(s.clone())));
            child_ctx.child(list_pane(state_for_list, false, Some(folder_bar)));
        });

        let state_for_reader = state.clone();
        let reader_host = HostedView::new(&scope, parent, registry_key, move |child_ctx| {
            child_ctx.child(reader_pane(state_for_reader));
        });

        let left_pane = make_split_pane(
            mtm,
            NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(SIDEBAR_WIDTH, 620.0)),
            list_host.view(),
        );
        let right_pane = make_split_pane(
            mtm,
            NSRect::new(
                NSPoint::new(SIDEBAR_WIDTH + 1.0, 0.0),
                NSSize::new(960.0 - SIDEBAR_WIDTH - 1.0, 620.0),
            ),
            reader_host.view(),
        );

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

fn make_split_pane(
    mtm: MainThreadMarker,
    frame: NSRect,
    hosted_view: Option<Retained<NSView>>,
) -> Retained<NSView> {
    let pane = NSView::initWithFrame(mtm.alloc(), frame);
    if let Some(child) = hosted_view {
        child.setTranslatesAutoresizingMaskIntoConstraints(false);
        pane.addSubview(&child);
        let constraints = NSArray::from_retained_slice(&[
            child
                .leadingAnchor()
                .constraintEqualToAnchor(&pane.leadingAnchor()),
            child
                .trailingAnchor()
                .constraintEqualToAnchor(&pane.trailingAnchor()),
            child.topAnchor().constraintEqualToAnchor(&pane.topAnchor()),
            child
                .bottomAnchor()
                .constraintEqualToAnchor(&pane.bottomAnchor()),
        ]);
        NSLayoutConstraint::activateConstraints(&constraints);
    }
    pane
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
    use objc2_app_kit::NSApplication;
    use std::task::{Context, Waker};

    let mtm = MainThreadMarker::new().unwrap();
    let _app = NSApplication::sharedApplication(mtm);
    let parent = NSView::initWithFrame(
        mtm.alloc(),
        NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(960.0, 620.0)),
    );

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
    visible.update(false);
    // First tick disposes the Show branch (clearing the view registry signal);
    // second tick flushes MountHost's effect that detaches the removed view.
    tick();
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
