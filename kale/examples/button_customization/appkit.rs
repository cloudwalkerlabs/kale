use block2::RcBlock;
use kale::prelude::*;
use objc2::rc::Retained;
use objc2_app_kit::{NSButton, NSEventModifierFlags, NSViewFrameDidChangeNotification};
use objc2_foundation::{NSNotification, NSNotificationCenter, NSString};
use std::ptr::NonNull;

const KEY: kale::Prop<(), Retained<NSButton>, bool> = kale::Prop::new(|button, enabled| {
    button.setKeyEquivalentModifierMask(NSEventModifierFlags::Command);
    button.setKeyEquivalent(&NSString::from_str(if enabled { "a" } else { "" }));
});

pub fn customize(button: Button, shortcut: StoredSignal<bool>) -> Button {
    button.bind(KEY, shortcut)
}

fn observe_frame(ctx: &SetupContext, button: &NSButton, changed: impl Fn() + 'static) {
    let center = NSNotificationCenter::defaultCenter();
    let callback = RcBlock::new(move |_: NonNull<NSNotification>| changed());
    button.setPostsFrameChangedNotifications(true);
    // SAFETY: AppKit posts this view's frame notifications on the main thread.
    // The component removes the observer on that thread during cleanup.
    let observer = unsafe {
        center.addObserverForName_object_queue_usingBlock(
            Some(NSViewFrameDidChangeNotification),
            Some(button.as_ref()),
            None,
            &callback,
        )
    };
    ctx.on_cleanup(move || unsafe { center.removeObserver(observer.as_ref()) });
}

pub fn check() {
    use kale::platform::appkit::mount_view;
    use objc2_app_kit::{NSApplication, NSView};
    use objc2_foundation::{MainThreadMarker, NSSize};
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;
    use std::task::{Context, Waker};

    let mtm = MainThreadMarker::new().unwrap();
    let _app = NSApplication::sharedApplication(mtm);
    let parent = NSView::new(mtm);
    parent.setFrameSize(NSSize::new(400.0, 100.0));
    let changes = Rc::new(Cell::new(0));
    let handle = Rc::new(RefCell::new(None));
    let mut state = None;
    let mounted = mount_view(&parent, |ctx| {
        let visible = ctx.create_signal(true);
        let count = ctx.create_signal(0);
        let shortcut = ctx.create_signal(false);
        state = Some((
            ctx.scope(),
            visible.clone(),
            count.clone(),
            shortcut.clone(),
        ));
        let changes = changes.clone();
        let handle = handle.clone();
        let child = Show::new(
            move || visible.read(),
            move || {
                let changes = changes.clone();
                let handle = handle.clone();
                let shortcut = shortcut.clone();
                Box::new(
                    super::archive_button(count.clone(), shortcut.clone()).on_setup(
                        move |ctx, button| {
                            assert!(button.bezelColor().is_some());
                            assert_eq!(
                                button.keyEquivalent().to_string(),
                                if shortcut.read() { "a" } else { "" }
                            );
                            assert!(button.target().is_some());
                            *handle.borrow_mut() = Some(button.clone());
                            observe_frame(ctx, button, move || changes.set(changes.get() + 1));
                        },
                    ),
                )
            },
            || Box::new(()),
        );
        ctx.child(ThemeProvider::new(Theme::default().into_signal(), |_| {
            Stack::new().child(child)
        }));
    });
    let (scope, visible, count, shortcut) = state.unwrap();
    let tick = || {
        scope.tick(&mut Context::from_waker(Waker::noop()));
        parent.layoutSubtreeIfNeeded();
    };
    let stack = parent
        .subviews()
        .objectAtIndex(0)
        .subviews()
        .objectAtIndex(0);
    let live_button = || {
        let button = handle.borrow().clone().unwrap();
        assert_eq!(stack.subviews().len(), 1);
        assert!(std::ptr::eq(
            &*button as &NSView,
            &*stack.subviews().objectAtIndex(0)
        ));
        assert_eq!(button.frame().size.height, 32.0);
        button
    };
    let move_button = |button: &NSButton| {
        let mut origin = button.frame().origin;
        origin.x += 1.0;
        button.setFrameOrigin(origin);
    };
    tick();
    let first = live_button();
    assert_eq!(first.title().to_string(), "Archive (0)");
    assert!(first.keyEquivalent().is_empty());
    shortcut.update(true);
    tick();
    assert_eq!(first.keyEquivalent().to_string(), "a");
    assert_eq!(
        first.keyEquivalentModifierMask(),
        NSEventModifierFlags::Command
    );
    // SAFETY: Kale installed the target and matching action on the live button.
    unsafe { first.performClick(None) };
    tick();
    assert_eq!(count.read(), 1);
    assert_eq!(first.title().to_string(), "Archive (1)");
    assert_eq!(first.keyEquivalent().to_string(), "a");
    changes.set(0);
    move_button(&first);
    assert_eq!(changes.get(), 1);

    visible.update(false);
    tick();
    assert!(stack.subviews().is_empty());
    assert!(first.target().is_none());
    visible.update(true);
    tick();
    let second = live_button();
    assert!(!std::ptr::eq(&*first, &*second));
    assert_eq!(second.title().to_string(), "Archive (1)");
    assert_eq!(second.keyEquivalent().to_string(), "a");
    changes.set(0);
    move_button(&first);
    assert_eq!(changes.get(), 0);
    move_button(&second);
    assert_eq!(changes.get(), 1);
    // SAFETY: The remounted button has its own Kale action.
    unsafe { second.performClick(None) };
    tick();
    assert_eq!(count.read(), 2);
    drop(mounted);
    changes.set(0);
    move_button(&second);
    assert_eq!(changes.get(), 0);
    println!("AppKit button customization checks passed");
}
