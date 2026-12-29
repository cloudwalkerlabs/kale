use kale::platform::appkit::{button, native_view};
use kale::prelude::*;
use objc2_app_kit::NSButton;
use objc2_foundation::MainThreadMarker;

fn counter(visible: StoredSignal<bool>, clicks: StoredSignal<u32>) -> Show {
    Show::new(
        move || visible.read(),
        move || {
            let count = clicks.clone();
            let title = clicks.clone().map_value(|n| match n {
                0 => "Click".to_owned(),
                n => format!("Native button clicked {n} times"),
            });
            Box::new(
                native_view(move |ctx| {
                    let button = NSButton::new(MainThreadMarker::new().unwrap());
                    button::on_action(ctx, &button, move || count.update(count.read() + 1));
                    button
                })
                .bind(button::PROP_TITLE, title)
                .modifier(Modifier::new().height(32usize)),
            )
        },
        || Box::new(()),
    )
}

pub fn run() {
    if std::env::args().any(|arg| arg == "--check") {
        check();
        return;
    }

    kale::platform::appkit::run_app(|ctx| {
        let visible = ctx.create_signal(true);
        let clicks = ctx.create_signal(0);
        let content = Flex::new(
            FlexProps {
                direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                gap: FlexUnit::Absolute(16),
                ..Default::default()
            }
            .into_signal(),
        )
        .with_child(|_| {
            Button::new("Show or hide native button", {
                let visible = visible.clone();
                move || visible.update(!visible.read())
            })
        })
        .with_child(|_| Stack::new().child(counter(visible, clicks)))
        .modifier(Modifier::new().paddings(EdgeInsets::all(16)));
        ctx.child(Window::new("Native view", content, 400.0, 160.0));
    });
}

// Run on the main thread and inspect actual AppKit frames and target/action
// state. Keep the old button alive to exercise cleanup independently of Drop.
fn check() {
    use kale::platform::appkit::mount_view;
    use objc2_app_kit::{NSApplication, NSView};
    use objc2_foundation::NSSize;
    use std::task::{Context, Waker};

    let mtm = MainThreadMarker::new().unwrap();
    let _app = NSApplication::sharedApplication(mtm);
    for stack in [false, true] {
        let parent = NSView::new(mtm);
        parent.setFrameSize(NSSize::new(400.0, 100.0));
        let mut state = None;
        let mounted = mount_view(&parent, |ctx| {
            let visible = ctx.create_signal(true);
            let clicks = ctx.create_signal(0);
            let child = counter(visible.clone(), clicks.clone());
            state = Some((ctx.scope(), visible, clicks));
            if stack {
                ctx.child(Stack::new().child(child));
            } else {
                ctx.child(Flex::new(FlexProps::default().into_signal()).with_child(|_| child));
            }
        });
        let (scope, visible, clicks) = state.unwrap();
        let layout = || {
            scope.tick(&mut Context::from_waker(Waker::noop()));
            parent.layoutSubtreeIfNeeded();
        };
        let container = parent
            .subviews()
            .objectAtIndex(0)
            .subviews()
            .objectAtIndex(0);
        let only_button = || {
            let views = container.subviews();
            assert_eq!(views.len(), 1);
            views.objectAtIndex(0).downcast::<NSButton>().unwrap()
        };
        layout();
        let first = only_button();
        let initial = first.frame().size;
        assert_eq!(initial.height, 32.0);
        assert!(initial.width > 0.0);
        // SAFETY: The factory installed a matching target and action.
        unsafe { first.performClick(None) };
        layout();
        assert_eq!(clicks.read(), 1);
        assert_eq!(first.title().to_string(), "Native button clicked 1 times");
        assert!(first.frame().size.width > initial.width);

        visible.update(false);
        layout();
        assert!(container.subviews().is_empty());
        assert!(first.target().is_none());
        assert!(first.action().is_none());
        // Clicking the retained old button after unmount must be a no-op.
        unsafe { first.performClick(None) };
        layout();
        assert_eq!(clicks.read(), 1);

        visible.update(true);
        layout();
        let second = only_button();
        assert!(!std::ptr::eq(&*first, &*second));
        assert_eq!(second.title().to_string(), first.title().to_string());
        unsafe { second.performClick(None) };
        layout();
        assert_eq!(clicks.read(), 2);
        drop(mounted);
        assert!(second.target().is_none());
        assert!(parent.subviews().is_empty());
    }

    // Disposing the component synchronously from inside its own action callback
    // must keep ActionTarget alive until the callback returns.
    let parent = NSView::new(mtm);
    parent.setFrameSize(NSSize::new(200.0, 100.0));
    let dispose_target = std::rc::Rc::new(std::cell::RefCell::new(None));
    let dispose_target_init = dispose_target.clone();
    let mounted = mount_view(&parent, |ctx| {
        let scope = ctx.scope();
        let child_id = std::rc::Rc::new(std::cell::Cell::new(None));
        let child_id_for_action = child_id.clone();
        let id = ctx.child(native_view(move |ctx| {
            let button = NSButton::new(MainThreadMarker::new().unwrap());
            let scope = scope.clone();
            let fired = std::rc::Rc::new(std::cell::Cell::new(0u32));
            let fired_check = fired.clone();
            button::on_action(ctx, &button, move || {
                if let Some(id) = child_id_for_action.get() {
                    scope.dispose_component(id);
                }
                // Access captured state after synchronous disposal.
                fired.set(fired.get() + 1);
            });
            *dispose_target_init.borrow_mut() = Some((button.clone(), fired_check));
            button
        }));
        child_id.set(Some(id));
    });
    let (button, fired) = dispose_target.borrow_mut().take().unwrap();
    // SAFETY: The factory installed a matching target and action.
    unsafe { button.performClick(None) };
    assert_eq!(fired.get(), 1);
    assert!(button.target().is_none());
    assert!(button.action().is_none());
    drop(mounted);

    println!("AppKit Flex and Stack checks passed");
}
