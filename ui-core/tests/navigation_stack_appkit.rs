#[cfg(target_os = "macos")]
fn main() {
    use kale_core::{ReactiveScope, SetupContext, Signal};
    use kale_ui_core::appkit::label::Label;
    use kale_ui_core::appkit::mount_view;
    use kale_ui_core::appkit::platform::AppKit;
    use kale_ui_core::widgets::{
        Label as _, NavBarAction, NavRouteOptions, NavStack, NavigationStack,
    };
    use objc2::rc::Retained;
    use objc2_app_kit::{NSAccessibility, NSApplication, NSButton, NSTextField, NSView};
    use objc2_foundation::{MainThreadMarker, NSSize};
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;
    use std::task::{Context, Waker};

    let mtm = MainThreadMarker::new().expect("must run on the main thread");
    let _app = NSApplication::sharedApplication(mtm);

    fn tick_and_layout(scope: &ReactiveScope, parent: &NSView) {
        scope.tick(&mut Context::from_waker(Waker::noop()));
        parent.layoutSubtreeIfNeeded();
    }

    fn visible_page(parent: &NSView) -> Retained<NSView> {
        let root_host = parent.subviews().objectAtIndex(0);
        let nav_container = root_host.subviews().objectAtIndex(0);
        let visible: Vec<_> = nav_container
            .subviews()
            .into_iter()
            .filter(|v| !v.isHidden())
            .collect();
        assert_eq!(visible.len(), 1, "expected exactly one visible route page");
        visible.into_iter().next().unwrap()
    }

    fn bar_views(page: &NSView) -> Option<(Retained<NSView>, Retained<NSView>)> {
        if page.class().name().to_str().ok() != Some("KaleAppKitNavPageView") {
            return None;
        }
        let subviews = page.subviews();
        assert_eq!(subviews.len(), 2, "NavPageView must have bar + content");
        Some((subviews.objectAtIndex(0), subviews.objectAtIndex(1)))
    }

    fn bar_items(bar: &NSView) -> Vec<Retained<NSView>> {
        let mut items = Vec::new();
        for sub in bar.subviews() {
            if sub.class().name().to_str().ok() == Some("NSView") {
                items.extend(sub.subviews());
            } else {
                items.push(sub);
            }
        }
        items
    }

    fn bar_title(bar: &NSView) -> String {
        for sub in bar_items(bar) {
            if let Ok(tf) = sub.downcast::<NSTextField>() {
                return tf.stringValue().to_string();
            }
        }
        panic!("expected title NSTextField in navigation bar");
    }

    fn bar_button_by_a11y(bar: &NSView, label: &str) -> Option<Retained<NSButton>> {
        for sub in bar_items(bar) {
            if let Ok(btn) = sub.downcast::<NSButton>()
                && !btn.isHidden()
                && btn
                    .accessibilityLabel()
                    .is_some_and(|l| l.to_string() == label)
            {
                return Some(btn);
            }
        }
        None
    }

    // 1. Static `.title(...)`: mounts 44pt bar, displays title on root/push/pop,
    //    and wires Back button to pop.
    {
        let parent = NSView::new(mtm);
        parent.setFrameSize(NSSize::new(400.0, 300.0));
        let nav_slot: Rc<RefCell<Option<NavStack<&'static str>>>> = Rc::new(RefCell::new(None));
        let scope_slot: Rc<RefCell<Option<ReactiveScope>>> = Rc::new(RefCell::new(None));

        let nav_out = nav_slot.clone();
        let scope_out = scope_slot.clone();
        let _mounted = mount_view(&parent, move |ctx: &mut SetupContext| {
            let nav = NavStack::new(ctx, "Inbox");
            *nav_out.borrow_mut() = Some(nav.clone());
            *scope_out.borrow_mut() = Some(ctx.scope());
            ctx.child(
                NavigationStack::<AppKit, &'static str>::new(nav, |route| {
                    Box::new(Label::new(format!("Body: {}", *route)))
                })
                .title(|route| route.to_string()),
            );
        });
        let scope = scope_slot.borrow().clone().unwrap();
        let nav = nav_slot.borrow().clone().unwrap();
        tick_and_layout(&scope, &parent);

        // Root route: bar mounted, title is "Inbox", no Back button, content shifted by 44pt.
        let page = visible_page(&parent);
        let (bar, content) = bar_views(&page).expect("title-only stack must mount bar on AppKit");
        assert_eq!(bar_title(&bar), "Inbox");
        assert!(bar_button_by_a11y(&bar, "Back").is_none());
        assert_eq!(bar.frame().size.height, 44.0);
        assert_eq!(content.frame().origin.y, 44.0);
        assert_eq!(content.frame().size.height, 256.0);

        // Push route: title is "Message", Back button appears.
        nav.push("Message");
        tick_and_layout(&scope, &parent);
        let page = visible_page(&parent);
        let (bar, content) = bar_views(&page).expect("pushed route must mount bar");
        assert_eq!(bar_title(&bar), "Message");
        assert_eq!(content.frame().size.height, 256.0);
        let back = bar_button_by_a11y(&bar, "Back").expect("pushed route must show Back button");

        // Click native Back button -> pops back to "Inbox".
        // SAFETY: Kale installed ActionTarget and selector on the Back NSButton.
        unsafe { back.performClick(None) };
        tick_and_layout(&scope, &parent);
        assert!(!nav.can_pop().read());
        let page = visible_page(&parent);
        let (bar, _) = bar_views(&page).expect("root route still has bar");
        assert_eq!(bar_title(&bar), "Inbox");
        assert!(bar_button_by_a11y(&bar, "Back").is_none());

        // Push again and pop programmatically -> returns to "Inbox".
        nav.push("Message");
        tick_and_layout(&scope, &parent);
        assert_eq!(
            bar_title(&bar_views(&visible_page(&parent)).unwrap().0),
            "Message"
        );
        assert!(nav.pop().is_some());
        tick_and_layout(&scope, &parent);
        let (bar, _) = bar_views(&visible_page(&parent)).unwrap();
        assert_eq!(bar_title(&bar), "Inbox");
        assert!(bar_button_by_a11y(&bar, "Back").is_none());
    }

    // 2. Default (neither `.title` nor `.route_options`): stays barless at full 300pt height.
    {
        let parent = NSView::new(mtm);
        parent.setFrameSize(NSSize::new(400.0, 300.0));
        let nav_slot: Rc<RefCell<Option<NavStack<&'static str>>>> = Rc::new(RefCell::new(None));
        let scope_slot: Rc<RefCell<Option<ReactiveScope>>> = Rc::new(RefCell::new(None));

        let nav_out = nav_slot.clone();
        let scope_out = scope_slot.clone();
        let _mounted = mount_view(&parent, move |ctx: &mut SetupContext| {
            let nav = NavStack::new(ctx, "Inbox");
            *nav_out.borrow_mut() = Some(nav.clone());
            *scope_out.borrow_mut() = Some(ctx.scope());
            ctx.child(NavigationStack::<AppKit, &'static str>::new(nav, |route| {
                Box::new(Label::new(format!("Body: {}", *route)))
            }));
        });
        let scope = scope_slot.borrow().clone().unwrap();
        let nav = nav_slot.borrow().clone().unwrap();
        tick_and_layout(&scope, &parent);

        let page = visible_page(&parent);
        assert!(
            bar_views(&page).is_none(),
            "default stack must remain barless"
        );
        assert_eq!(page.frame().size.height, 300.0);

        nav.push("Message");
        tick_and_layout(&scope, &parent);
        let page = visible_page(&parent);
        assert!(
            bar_views(&page).is_none(),
            "pushed default stack must remain barless"
        );
        assert_eq!(page.frame().size.height, 300.0);
    }

    // 3. Explicit empty `.title(|_| String::new())`: still mounts bar and Back button on push.
    {
        let parent = NSView::new(mtm);
        parent.setFrameSize(NSSize::new(400.0, 300.0));
        let nav_slot: Rc<RefCell<Option<NavStack<&'static str>>>> = Rc::new(RefCell::new(None));
        let scope_slot: Rc<RefCell<Option<ReactiveScope>>> = Rc::new(RefCell::new(None));

        let nav_out = nav_slot.clone();
        let scope_out = scope_slot.clone();
        let _mounted = mount_view(&parent, move |ctx: &mut SetupContext| {
            let nav = NavStack::new(ctx, "Inbox");
            *nav_out.borrow_mut() = Some(nav.clone());
            *scope_out.borrow_mut() = Some(ctx.scope());
            ctx.child(
                NavigationStack::<AppKit, &'static str>::new(nav, |route| {
                    Box::new(Label::new(format!("Body: {}", *route)))
                })
                .title(|_| String::new()),
            );
        });
        let scope = scope_slot.borrow().clone().unwrap();
        let nav = nav_slot.borrow().clone().unwrap();
        tick_and_layout(&scope, &parent);

        let (bar, content) =
            bar_views(&visible_page(&parent)).expect("explicit empty title must still mount bar");
        assert_eq!(bar_title(&bar), "");
        assert_eq!(content.frame().size.height, 256.0);
        assert!(bar_button_by_a11y(&bar, "Back").is_none());

        nav.push("Message");
        tick_and_layout(&scope, &parent);
        let (bar, _) = bar_views(&visible_page(&parent)).unwrap();
        assert_eq!(bar_title(&bar), "");
        let back = bar_button_by_a11y(&bar, "Back").expect("Back button with empty title");
        // SAFETY: Kale installed ActionTarget and selector on the Back NSButton.
        unsafe { back.performClick(None) };
        tick_and_layout(&scope, &parent);
        assert!(!nav.can_pop().read());
    }

    // 4. Precedence when both `.title` and `.route_options` are called (both orders).
    for options_first in [false, true] {
        let parent = NSView::new(mtm);
        parent.setFrameSize(NSSize::new(400.0, 300.0));
        let nav_slot: Rc<RefCell<Option<NavStack<&'static str>>>> = Rc::new(RefCell::new(None));
        let scope_slot: Rc<RefCell<Option<ReactiveScope>>> = Rc::new(RefCell::new(None));
        let taps = Rc::new(Cell::new(0usize));

        let nav_out = nav_slot.clone();
        let scope_out = scope_slot.clone();
        let taps_out = taps.clone();
        let _mounted = mount_view(&parent, move |ctx: &mut SetupContext| {
            let nav = NavStack::new(ctx, "Inbox");
            *nav_out.borrow_mut() = Some(nav.clone());
            *scope_out.borrow_mut() = Some(ctx.scope());
            let stack = NavigationStack::<AppKit, &'static str>::new(nav, |route| {
                Box::new(Label::new(format!("Body: {}", *route)))
            });
            let make_options = move |route: &&'static str| {
                let taps = taps_out.clone();
                NavRouteOptions::new(format!("Options: {route}")).trailing(NavBarAction::new(
                    "Compose",
                    move || {
                        taps.set(taps.get() + 1);
                    },
                ))
            };
            let stack = if options_first {
                stack
                    .route_options(make_options)
                    .title(|route| format!("Title: {route}"))
            } else {
                stack
                    .title(|route| format!("Title: {route}"))
                    .route_options(make_options)
            };
            ctx.child(stack);
        });
        let scope = scope_slot.borrow().clone().unwrap();
        let nav = nav_slot.borrow().clone().unwrap();
        tick_and_layout(&scope, &parent);

        let (bar, _) = bar_views(&visible_page(&parent)).unwrap();
        assert_eq!(bar_title(&bar), "Options: Inbox");
        let compose = bar_button_by_a11y(&bar, "Compose").expect("route_options action button");
        // SAFETY: Kale installed ActionTarget and selector on the action NSButton.
        unsafe { compose.performClick(None) };
        assert_eq!(taps.get(), 1);

        nav.push("Message");
        tick_and_layout(&scope, &parent);
        let (bar, _) = bar_views(&visible_page(&parent)).unwrap();
        assert_eq!(bar_title(&bar), "Options: Message");
        let back = bar_button_by_a11y(&bar, "Back").expect("Back button");
        // SAFETY: Kale installed ActionTarget and selector on the Back NSButton.
        unsafe { back.performClick(None) };
        tick_and_layout(&scope, &parent);
        let (bar, _) = bar_views(&visible_page(&parent)).unwrap();
        assert_eq!(bar_title(&bar), "Options: Inbox");
    }

    println!("AppKit NavigationStack checks passed");
}

#[cfg(not(target_os = "macos"))]
fn main() {}
