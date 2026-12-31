#[cfg(any(target_os = "macos", target_os = "linux"))]
fn main() {
    use gtk4::prelude::*;
    use kale_core::{ComponentId, ReactiveScope, SetupContext, Signal};
    use kale_ui_core::gtk::label::Label;
    use kale_ui_core::gtk::platform::Gtk;
    use kale_ui_core::widgets::{
        Label as _, Modifier, NativeViewRegistry, NavBarAction, NavRouteOptions, NavStack,
        NavigationStack, Platform,
    };
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;
    use std::task::{Context, Waker};

    if gtk4::init().is_err() {
        eprintln!("Skipping GTK NavigationStack test: no display available");
        return;
    }

    struct SingleHost(RefCell<Option<gtk4::Widget>>);

    impl NativeViewRegistry<gtk4::Widget> for SingleHost {
        fn update_view(&self, _id: ComponentId, view: gtk4::Widget, _modifier: Modifier) {
            *self.0.borrow_mut() = Some(view);
        }

        fn clear_view(&self, _id: ComponentId, _view: gtk4::Widget) {
            *self.0.borrow_mut() = None;
        }
    }

    fn tick(scope: &ReactiveScope) {
        scope.tick(&mut Context::from_waker(Waker::noop()));
    }

    fn mount_gtk_stack(
        build: impl FnOnce(&mut SetupContext) -> NavStack<&'static str>,
    ) -> (ReactiveScope, NavStack<&'static str>, gtk4::Stack) {
        let scope = ReactiveScope::new();
        let mut ctx = SetupContext::new_root(&scope);
        let host = Rc::new(SingleHost(RefCell::new(None)));
        ctx.set_static_context(
            Gtk::native_view_registry_key(),
            host.clone() as Rc<dyn NativeViewRegistry<gtk4::Widget>>,
        );
        let nav = build(&mut ctx);
        tick(&scope);
        let root = host
            .0
            .borrow()
            .clone()
            .expect("NavigationStack must register a root widget");
        let stack = root
            .downcast::<gtk4::Stack>()
            .expect("NavigationStack root must be gtk4::Stack");
        (scope, nav, stack)
    }

    fn header_bar(page: &gtk4::Widget) -> Option<gtk4::HeaderBar> {
        let page_box = page.clone().downcast::<gtk4::Box>().ok()?;
        let first = page_box.first_child()?;
        first.downcast::<gtk4::HeaderBar>().ok()
    }

    fn header_title(header: &gtk4::HeaderBar) -> String {
        header
            .title_widget()
            .expect("HeaderBar title widget")
            .downcast::<gtk4::Label>()
            .expect("title widget must be gtk4::Label")
            .text()
            .to_string()
    }

    fn find_button_by_tooltip(root: &gtk4::Widget, tooltip: &str) -> Option<gtk4::Button> {
        if let Ok(btn) = root.clone().downcast::<gtk4::Button>()
            && btn.tooltip_text().is_some_and(|t| t == tooltip)
        {
            return Some(btn);
        }
        let mut child = root.first_child();
        while let Some(c) = child {
            if let Some(found) = find_button_by_tooltip(&c, tooltip) {
                return Some(found);
            }
            child = c.next_sibling();
        }
        None
    }

    // 1. Static `.title(...)`: mounts HeaderBar, shows title on root/push/pop, Back pops.
    {
        let (scope, nav, stack) = mount_gtk_stack(|ctx| {
            let nav = NavStack::new(ctx, "Inbox");
            ctx.child(
                NavigationStack::<Gtk, &'static str>::new(nav.clone(), |route| {
                    Box::new(Label::new(format!("Body: {}", *route)))
                })
                .title(|route| route.to_string()),
            );
            nav
        });

        let page = stack.visible_child().expect("root page");
        let header = header_bar(&page).expect("title-only stack must mount HeaderBar on GTK");
        assert_eq!(header_title(&header), "Inbox");
        assert!(find_button_by_tooltip(header.upcast_ref(), "Back").is_none());

        nav.push("Message");
        tick(&scope);
        let page = stack.visible_child().expect("pushed page");
        let header = header_bar(&page).expect("pushed page must mount HeaderBar");
        assert_eq!(header_title(&header), "Message");
        let back = find_button_by_tooltip(header.upcast_ref(), "Back")
            .expect("pushed page must show Back button");
        back.emit_clicked();
        tick(&scope);
        assert!(!nav.can_pop().read());

        let page = stack.visible_child().expect("root page after pop");
        let header = header_bar(&page).expect("root page keeps HeaderBar");
        assert_eq!(header_title(&header), "Inbox");
        assert!(find_button_by_tooltip(header.upcast_ref(), "Back").is_none());
    }

    // 2. Default (neither `.title` nor `.route_options`): stays barless.
    {
        let (scope, nav, stack) = mount_gtk_stack(|ctx| {
            let nav = NavStack::new(ctx, "Inbox");
            ctx.child(NavigationStack::<Gtk, &'static str>::new(
                nav.clone(),
                |route| Box::new(Label::new(format!("Body: {}", *route))),
            ));
            nav
        });

        let page = stack.visible_child().expect("root page");
        assert!(
            header_bar(&page).is_none(),
            "default stack must remain barless"
        );

        nav.push("Message");
        tick(&scope);
        let page = stack.visible_child().expect("pushed page");
        assert!(
            header_bar(&page).is_none(),
            "pushed default stack must remain barless"
        );
    }

    // 3. Explicit empty `.title(|_| String::new())`: mounts HeaderBar + Back on push.
    {
        let (scope, nav, stack) = mount_gtk_stack(|ctx| {
            let nav = NavStack::new(ctx, "Inbox");
            ctx.child(
                NavigationStack::<Gtk, &'static str>::new(nav.clone(), |route| {
                    Box::new(Label::new(format!("Body: {}", *route)))
                })
                .title(|_| String::new()),
            );
            nav
        });

        let page = stack.visible_child().expect("root page");
        let header = header_bar(&page).expect("explicit empty title must mount HeaderBar");
        assert_eq!(header_title(&header), "");
        assert!(find_button_by_tooltip(header.upcast_ref(), "Back").is_none());

        nav.push("Message");
        tick(&scope);
        let page = stack.visible_child().expect("pushed page");
        let header = header_bar(&page).expect("pushed page with empty title must mount HeaderBar");
        assert_eq!(header_title(&header), "");
        let back = find_button_by_tooltip(header.upcast_ref(), "Back")
            .expect("Back button must exist with empty title");
        back.emit_clicked();
        tick(&scope);
        assert!(!nav.can_pop().read());
    }

    // 4. Precedence when both `.title` and `.route_options` are called (both orders).
    for options_first in [false, true] {
        let taps = Rc::new(Cell::new(0usize));
        let taps_setup = taps.clone();
        let (scope, nav, stack) = mount_gtk_stack(move |ctx| {
            let nav = NavStack::new(ctx, "Inbox");
            let stack = NavigationStack::<Gtk, &'static str>::new(nav.clone(), |route| {
                Box::new(Label::new(format!("Body: {}", *route)))
            });
            let make_options = move |route: &&'static str| {
                let taps = taps_setup.clone();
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
            nav
        });

        let header = header_bar(&stack.visible_child().unwrap()).unwrap();
        assert_eq!(header_title(&header), "Options: Inbox");
        let compose = find_button_by_tooltip(header.upcast_ref(), "Compose")
            .expect("route_options action button");
        compose.emit_clicked();
        assert_eq!(taps.get(), 1);

        nav.push("Message");
        tick(&scope);
        let header = header_bar(&stack.visible_child().unwrap()).unwrap();
        assert_eq!(header_title(&header), "Options: Message");
        let back = find_button_by_tooltip(header.upcast_ref(), "Back").unwrap();
        back.emit_clicked();
        tick(&scope);
        let header = header_bar(&stack.visible_child().unwrap()).unwrap();
        assert_eq!(header_title(&header), "Options: Inbox");
    }

    println!("GTK NavigationStack checks passed");
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn main() {}
