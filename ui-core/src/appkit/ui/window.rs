use crate::apple_view_props;
use crate::widgets::{
    CONTENT_BOUNDS, CommonModifiers, CommonWindow, ContentBounds, EdgeInsets, InputEvent,
    InputHandler, Key, KeyModifiers, KeyShortcut, Modifier, NativeView, NativeViewRegistry, Point,
    PointerButton, PointerPhase, SHORTCUT_REGISTRY, ShortcutRegistry,
};
use kale_core::{
    BoxedComponent, Component, ComponentId, ContextKey, IntoSignal, SetupContext, Signal,
    StoredSignal,
};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{DefinedClass, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::*;
use objc2_foundation::*;
use std::cell::{Cell, OnceCell, RefCell};
use std::rc::Rc;

thread_local! {
    static OPEN_WINDOWS: Cell<usize> = const { Cell::new(0) };
}

struct WindowDelegateState {
    on_close_request: Option<Rc<dyn Fn() -> bool>>,
    closed: Cell<bool>,
    report_focus: RefCell<Option<Rc<dyn Fn(bool)>>>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "AppWindowDelegate"]
    #[ivars = WindowDelegateState]
    struct AppWindowDelegate;

    unsafe impl NSObjectProtocol for AppWindowDelegate {}

    unsafe impl NSWindowDelegate for AppWindowDelegate {
        #[unsafe(method(windowDidBecomeKey:))]
        fn window_did_become_key(&self, notification: &NSNotification) {
            self.report_focus(true);
            if let Some(obj) = notification.object()
                && let Ok(window) = obj.downcast::<NSWindow>()
            {
                super::menu_bar::on_window_became_key(Retained::as_ptr(&window) as usize);
            }
        }

        #[unsafe(method(windowDidResignKey:))]
        fn window_did_resign_key(&self, _: &NSNotification) {
            self.report_focus(false);
        }

        #[unsafe(method(windowShouldClose:))]
        fn window_should_close(&self, _: &NSWindow) -> bool {
            self.ivars()
                .on_close_request
                .as_ref()
                .map_or(true, |handler| handler())
        }

        #[unsafe(method(windowWillClose:))]
        fn window_will_close(&self, notification: &NSNotification) {
            if let Some(obj) = notification.object()
                && let Ok(window) = obj.downcast::<NSWindow>()
            {
                super::menu_bar::on_window_closed(Retained::as_ptr(&window) as usize);
            }
            self.report_focus(false);
            if !self.ivars().closed.replace(true) {
                let remaining = OPEN_WINDOWS.with(|count| {
                    let next = count.get().saturating_sub(1);
                    count.set(next);
                    next
                });
                super::tray::on_window_count_changed(remaining);
                if remaining == 0 && !super::tray::has_keep_alive() {
                    crate::appkit::stop_app();
                }
            }
        }
    }
);

impl AppWindowDelegate {
    fn report_focus(&self, focused: bool) {
        if let Some(report) = self.ivars().report_focus.borrow().as_ref() {
            report(focused);
        }
    }

    pub(super) fn new(
        mtm: MainThreadMarker,
        on_close_request: Option<Rc<dyn Fn() -> bool>>,
    ) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(WindowDelegateState {
            on_close_request,
            closed: Cell::new(false),
            report_focus: Default::default(),
        });
        unsafe { msg_send![super(this), init] }
    }
}

#[derive(Default)]
struct KaleWindowState {
    on_input: RefCell<Option<InputHandler>>,
    last_key_down: Cell<Option<(usize, f64, u16)>>,
}

define_class!(
    #[unsafe(super(NSWindow))]
    #[thread_kind = MainThreadOnly]
    #[name = "KaleWindow"]
    #[ivars = KaleWindowState]
    struct KaleWindow;

    impl KaleWindow {
        #[unsafe(method(performKeyEquivalent:))]
        fn perform_key_equivalent(&self, event: &NSEvent) -> bool {
            // NSApplication dispatches Command-modified key equivalents here
            // before sendEvent: and skips sendEvent: if a control or shortcut
            // handles the key.
            if event.r#type() == NSEventType::KeyDown {
                self.observe_event(event);
            }
            unsafe { msg_send![super(self), performKeyEquivalent: event] }
        }

        #[unsafe(method(sendEvent:))]
        fn send_event(&self, event: &NSEvent) {
            self.observe_event(event);
            unsafe { let _: () = msg_send![super(self), sendEvent: event]; }
        }
    }
);

impl KaleWindow {
    fn observe_event(&self, event: &NSEvent) {
        let Some(handler) = self.ivars().on_input.borrow().clone() else {
            return;
        };
        if event.r#type() == NSEventType::KeyDown {
            let key = (
                event as *const NSEvent as usize,
                event.timestamp(),
                event.keyCode(),
            );
            if self.ivars().last_key_down.get() == Some(key) {
                return;
            }
            self.ivars().last_key_down.set(Some(key));
        }
        self.report_input(event, &handler);
    }

    fn report_input(&self, event: &NSEvent, handler: &InputHandler) {
        use NSEventType as Kind;
        let kind = event.r#type();
        let phase = match kind {
            Kind::KeyDown | Kind::KeyUp => {
                handler(InputEvent::Key {
                    key: logical_key(event),
                    code: event.keyCode().into(),
                    modifiers: key_modifiers(event),
                    pressed: kind == Kind::KeyDown,
                });
                return;
            }
            Kind::ScrollWheel => {
                if let Some(delta) =
                    scroll_wheel_delta(event.scrollingDeltaX(), event.scrollingDeltaY())
                {
                    handler(InputEvent::Scroll { delta });
                }
                return;
            }
            Kind::LeftMouseDown | Kind::RightMouseDown | Kind::OtherMouseDown => PointerPhase::Down,
            Kind::LeftMouseUp | Kind::RightMouseUp | Kind::OtherMouseUp => PointerPhase::Up,
            Kind::MouseMoved
            | Kind::LeftMouseDragged
            | Kind::RightMouseDragged
            | Kind::OtherMouseDragged => PointerPhase::Move,
            _ => return,
        };
        // Window coordinates start at the bottom left, even before the
        // content view has received its first layout pass.
        let position = content_top_left(event.locationInWindow(), self.contentLayoutRect());
        let button = match kind {
            Kind::LeftMouseDown | Kind::LeftMouseUp => Some(PointerButton::Primary),
            Kind::RightMouseDown | Kind::RightMouseUp => Some(PointerButton::Secondary),
            Kind::OtherMouseDown | Kind::OtherMouseUp if event.buttonNumber() == 2 => {
                Some(PointerButton::Middle)
            }
            Kind::OtherMouseDown | Kind::OtherMouseUp => Some(PointerButton::Other),
            _ => None,
        };
        handler(InputEvent::Pointer {
            phase,
            position,
            id: 0,
            button,
        });
    }
}

fn content_top_left(point: NSPoint, content: NSRect) -> Point {
    Point::new(
        (point.x - content.origin.x) as f32,
        (content.origin.y + content.size.height - point.y) as f32,
    )
}

fn scroll_wheel_delta(dx: f64, dy: f64) -> Option<Point> {
    let clean = |v: f64| if v == 0.0 { 0.0 } else { (-v) as f32 };
    let delta = Point::new(clean(dx), clean(dy));
    (delta.x != 0.0 || delta.y != 0.0).then_some(delta)
}

pub type Window = CommonWindow<Retained<NSView>>;

impl crate::widgets::DesktopWindow for Window {}

pub(super) static HOST_WINDOW: ContextKey<Retained<NSWindow>> = ContextKey::new();

apple_view_props! {
    Window on NSWindow {
        pub title: String;
    }
}

struct WindowViewRegistry {
    current_view: StoredSignal<Option<(Retained<NSView>, Modifier)>>,
}

#[derive(Default)]
struct MountState {
    content: RefCell<Option<(Retained<NSView>, EdgeInsets)>>,
    constraints: RefCell<Option<[Retained<NSLayoutConstraint>; 4]>>,
    constrain_content: bool,
    appearance: OnceCell<StoredSignal<Retained<objc2_app_kit::NSAppearance>>>,
    content_bounds: RefCell<Option<StoredSignal<ContentBounds>>>,
    pending_bounds: Cell<Option<ContentBounds>>,
    shortcuts: OnceCell<Rc<ShortcutRegistry>>,
    last_dispatched_key: Cell<Option<(f64, u16)>>,
}

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "KaleMountedView"]
    #[ivars = MountState]
    struct MountHost;

    impl MountHost {
        #[unsafe(method(layout))]
        fn layout(&self) {
            unsafe { let _: () = msg_send![super(self), layout]; }
            self.layout_content();
        }

        #[unsafe(method(viewDidChangeEffectiveAppearance))]
        fn appearance_changed(&self) {
            unsafe { let _: () = msg_send![super(self), viewDidChangeEffectiveAppearance]; }
            if let Some(appearance) = self.ivars().appearance.get() {
                appearance.update_if_changes(self.effectiveAppearance());
            }
        }

        #[unsafe(method(setFrameSize:))]
        fn set_frame_size(&self, size: NSSize) {
            unsafe { let _: () = msg_send![super(self), setFrameSize: size]; }
            self.setNeedsLayout(true);
            self.schedule_bounds(size);
        }

        #[unsafe(method(publishContentBounds:))]
        fn publish_content_bounds(&self, _: Option<&AnyObject>) {
            if let Some(bounds) = self.ivars().pending_bounds.take()
                && let Some(signal) = self.ivars().content_bounds.borrow().clone()
            {
                signal.update_if_changes(bounds);
            }
        }

        #[unsafe(method(performKeyEquivalent:))]
        fn perform_key_equivalent(&self, event: &NSEvent) -> bool {
            let flags = event.modifierFlags();
            let has_shortcut_modifier = flags.contains(NSEventModifierFlags::Command)
                || flags.contains(NSEventModifierFlags::Option);
            if has_shortcut_modifier && self.dispatch_shortcut_once(event) {
                true
            } else {
                unsafe { msg_send![super(self), performKeyEquivalent: event] }
            }
        }

        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            if self.dispatch_shortcut_once(event) {
                return;
            }
            unsafe {
                let _: () = msg_send![super(self), keyDown: event];
            }
        }

        #[unsafe(method(cancelOperation:))]
        fn cancel_operation(&self, sender: Option<&AnyObject>) {
            let mtm = MainThreadMarker::new().expect("cancelOperation on main thread");
            let current_key = NSApplication::sharedApplication(mtm)
                .currentEvent()
                .map(|event| (event.timestamp(), event.keyCode()));
            if let Some(key) = current_key
                && self.ivars().last_dispatched_key.get() == Some(key)
            {
                unsafe {
                    let _: () = msg_send![super(self), cancelOperation: sender];
                }
                return;
            }
            if let Some(key) = current_key {
                self.ivars().last_dispatched_key.set(Some(key));
            }
            if let Some(registry) = self.ivars().shortcuts.get()
                && registry.dispatch(KeyShortcut::plain(Key::Escape), self.text_input_focused())
            {
                return;
            }
            unsafe {
                let _: () = msg_send![super(self), cancelOperation: sender];
            }
        }
    }
);

impl MountHost {
    fn new(mtm: MainThreadMarker, frame: NSRect) -> Retained<Self> {
        Self::with_constraints(mtm, frame, false)
    }

    fn with_constraints(
        mtm: MainThreadMarker,
        frame: NSRect,
        constrain_content: bool,
    ) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(MountState {
            constrain_content,
            ..MountState::default()
        });
        unsafe { msg_send![super(this), initWithFrame: frame] }
    }

    fn provide_shortcuts(&self, ctx: &SetupContext) {
        let registry = Rc::new(ShortcutRegistry::new());
        let _ = self.ivars().shortcuts.set(registry.clone());
        ctx.set_static_context(&SHORTCUT_REGISTRY, registry);
    }

    fn text_input_focused(&self) -> bool {
        let Some(window) = self.window() else {
            return false;
        };
        let Some(responder) = window.firstResponder() else {
            return false;
        };
        responder.isKindOfClass(<NSText as objc2::ClassType>::class())
    }

    fn dispatch_shortcut_once(&self, event: &NSEvent) -> bool {
        let key = (event.timestamp(), event.keyCode());
        if self.ivars().last_dispatched_key.get() == Some(key) {
            return false;
        }
        self.ivars().last_dispatched_key.set(Some(key));
        let Some(registry) = self.ivars().shortcuts.get() else {
            return false;
        };
        let Some(shortcut) = shortcut_from_ns_event(event) else {
            return false;
        };
        registry.dispatch(shortcut, self.text_input_focused())
    }

    fn cancel_bounds_publication(&self) {
        if self.ivars().pending_bounds.take().is_some() {
            // SAFETY: Cancels the same selector queued on the main run loop.
            unsafe {
                NSRunLoop::currentRunLoop().cancelPerformSelector_target_argument(
                    sel!(publishContentBounds:),
                    self.as_ref(),
                    None,
                );
            }
        }
    }

    fn schedule_bounds(&self, size: NSSize) {
        if self.ivars().content_bounds.borrow().is_none() {
            return;
        }
        let bounds = ContentBounds::sanitized(size.width as f32, size.height as f32);
        if bounds.width == 0.0 || bounds.height == 0.0 {
            self.cancel_bounds_publication();
            return;
        }
        if self.ivars().pending_bounds.replace(Some(bounds)).is_none() {
            // AppKit can continue laying out a collection across frames of a
            // live resize. Publish in the default run-loop mode so structural
            // breakpoint switches cannot replace it during mouse tracking.
            // SAFETY: `publishContentBounds:` takes one optional object argument.
            unsafe {
                NSRunLoop::currentRunLoop().performSelector_target_argument_order_modes(
                    sel!(publishContentBounds:),
                    self.as_ref(),
                    None,
                    0,
                    &NSArray::from_slice(&[NSDefaultRunLoopMode]),
                );
            }
        }
    }

    fn provide_content_bounds(host: &Retained<Self>, ctx: &SetupContext, initial: ContentBounds) {
        let signal = ctx.provide_context(&CONTENT_BOUNDS, initial);
        *host.ivars().content_bounds.borrow_mut() = Some(signal);
        let host = host.clone();
        ctx.on_cleanup(move || {
            host.ivars().content_bounds.borrow_mut().take();
            host.cancel_bounds_publication();
        });
    }

    fn set_content(&self, content: Option<(Retained<NSView>, EdgeInsets)>) {
        let previous = self.ivars().content.replace(content.clone());
        let same_view =
            previous.as_ref().map(|(view, _)| view) == content.as_ref().map(|(view, _)| view);
        if !same_view {
            if let Some(old_constraints) = self.ivars().constraints.take() {
                let array = NSArray::from_retained_slice(&old_constraints);
                NSLayoutConstraint::deactivateConstraints(&array);
            }
            if let Some((view, _)) = previous {
                view.removeFromSuperview();
            }
            if let Some((view, padding)) = &content {
                self.addSubview(view);
                if self.ivars().constrain_content {
                    // Pin with Auto Layout so the content's intrinsicContentSize
                    // continues to enforce the NSWindow's minimum size.
                    view.setTranslatesAutoresizingMaskIntoConstraints(false);
                    let leading = view
                        .leadingAnchor()
                        .constraintEqualToAnchor(&self.leadingAnchor());
                    leading.setConstant(padding.left as f64);
                    let trailing = view
                        .trailingAnchor()
                        .constraintEqualToAnchor(&self.trailingAnchor());
                    trailing.setConstant(-(padding.right as f64));
                    let top = view.topAnchor().constraintEqualToAnchor(&self.topAnchor());
                    top.setConstant(padding.top as f64);
                    let bottom = view
                        .bottomAnchor()
                        .constraintEqualToAnchor(&self.bottomAnchor());
                    bottom.setConstant(-(padding.bottom as f64));
                    let constraints = [leading, trailing, top, bottom];
                    let array = NSArray::from_retained_slice(&constraints);
                    NSLayoutConstraint::activateConstraints(&array);
                    self.ivars().constraints.replace(Some(constraints));
                }
            }
        } else if self.ivars().constrain_content
            && let Some((_, padding)) = &content
            && let Some(constraints) = self.ivars().constraints.borrow().as_ref()
        {
            constraints[0].setConstant(padding.left as f64);
            constraints[1].setConstant(-(padding.right as f64));
            constraints[2].setConstant(padding.top as f64);
            constraints[3].setConstant(-(padding.bottom as f64));
        }
        self.layout_content();
    }

    fn layout_content(&self) {
        if self.ivars().constrain_content {
            return;
        }
        let Some((view, padding)) = self.ivars().content.borrow().clone() else {
            return;
        };
        let bounds = self.bounds();
        view.setFrame(NSRect::new(
            NSPoint::new(
                bounds.origin.x + padding.left as f64,
                bounds.origin.y + padding.bottom as f64,
            ),
            NSSize::new(
                (bounds.size.width - padding.left as f64 - padding.right as f64).max(0.0),
                (bounds.size.height - padding.top as f64 - padding.bottom as f64).max(0.0),
            ),
        ));
    }
}

pub use crate::apple::app_loop::MountedView;

fn shortcut_from_ns_event(event: &NSEvent) -> Option<KeyShortcut> {
    let flags = event.modifierFlags();
    if flags.contains(NSEventModifierFlags::Control) {
        return None;
    }
    Some(KeyShortcut::new(logical_key(event)?, key_modifiers(event)))
}

fn key_modifiers(event: &NSEvent) -> KeyModifiers {
    let flags = event.modifierFlags();
    KeyModifiers {
        primary: flags.contains(NSEventModifierFlags::Command),
        shift: flags.contains(NSEventModifierFlags::Shift),
        alt: flags.contains(NSEventModifierFlags::Option),
    }
}

fn logical_key(event: &NSEvent) -> Option<Key> {
    let key = match event.keyCode() {
        53 => Key::Escape,
        36 | 76 => Key::Enter,
        51 => Key::Backspace,
        117 => Key::Delete,
        48 => Key::Tab,
        126 => Key::Up,
        125 => Key::Down,
        123 => Key::Left,
        124 => Key::Right,
        115 => Key::Home,
        119 => Key::End,
        116 => Key::PageUp,
        121 => Key::PageDown,
        122 => Key::F(1),
        120 => Key::F(2),
        99 => Key::F(3),
        118 => Key::F(4),
        96 => Key::F(5),
        97 => Key::F(6),
        98 => Key::F(7),
        100 => Key::F(8),
        101 => Key::F(9),
        109 => Key::F(10),
        103 => Key::F(11),
        111 => Key::F(12),
        _ => return Key::from_characters(&event.charactersIgnoringModifiers()?.to_string()),
    };
    Some(key)
}

fn provide_locale(ctx: &SetupContext, mtm: MainThreadMarker) {
    crate::apple::provide_locale(ctx);
    let direction = if NSApplication::sharedApplication(mtm).userInterfaceLayoutDirection()
        == NSUserInterfaceLayoutDirection::RightToLeft
    {
        crate::widgets::LayoutDirection::Rtl
    } else {
        crate::widgets::LayoutDirection::Ltr
    };
    ctx.provide_context(&crate::widgets::LAYOUT_DIRECTION, direction);
}

/// Mounts a reactive subtree in a region of an existing AppKit view, on the
/// main thread. Give the host view its size through the native layout system.
pub fn mount_view(parent: &NSView, setup: impl FnOnce(&mut SetupContext)) -> MountedView {
    let mtm = MainThreadMarker::new().expect("mount_view must run on the main thread");
    let host = MountHost::new(mtm, parent.bounds());
    host.setAutoresizesSubviews(false);
    host.setAutoresizingMask(
        NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable,
    );
    parent.addSubview(&host);
    MountedView::new(mtm, |ctx| {
        provide_locale(ctx, mtm);
        let appearance = crate::appkit::appearance::provide(ctx, host.effectiveAppearance());
        let _ = host.ivars().appearance.set(appearance);
        let initial_size = host.bounds().size;
        MountHost::provide_content_bounds(
            &host,
            ctx,
            ContentBounds::sanitized(initial_size.width as f32, initial_size.height as f32),
        );
        let current_view = ctx.create_signal(None);
        host.provide_shortcuts(ctx);
        ctx.set_static_context(
            &super::VIEW_REGISTRY_KEY,
            Rc::new(WindowViewRegistry {
                current_view: current_view.clone(),
            }) as Rc<dyn NativeViewRegistry<_>>,
        );
        ctx.on_cleanup({
            let host = host.clone();
            move || host.removeFromSuperview()
        });
        super::file_picker::provide_host(ctx, &host);
        setup(ctx);
        ctx.create_effect(move |_, _| {
            host.set_content(current_view.read().map(|(view, modifier)| {
                let padding = modifier.get_paddings().read().unwrap_or_default();
                (view, padding)
            }));
        });
    })
}

/// Sets up a child in the parent's reactive scope on the UI thread.
/// The child inherits the parent's contexts and must register one stable
/// native root. Wrap changing or multiple roots in a container such as a Flex.
///
/// Attach and size the root returned by [`crate::widgets::HostedView::view`]
/// yourself. Keep the handle and the attached view until removal. Detach the
/// view before dropping the handle to dispose the subtree. Parent disposal
/// clears the registered root before the parent's cleanup runs.
///
/// Use [`pane`] for a separate viewport or [`mount_view`](super::super::mount_view)
/// when embedding Kale in an external host without a parent component.
pub fn host_child(
    ctx: &SetupContext,
    component: impl Component + 'static,
) -> crate::widgets::HostedView<Retained<NSView>> {
    crate::widgets::HostedView::new(
        &ctx.scope(),
        ctx.component_id(),
        &super::VIEW_REGISTRY_KEY,
        |child| {
            Box::new(component).setup(child);
        },
    )
}

/// Wraps content in a stable native root with its own viewport.
/// The child's [`CONTENT_BOUNDS`] starts at zero and follows the pane's
/// nonempty viewport after layout.
/// Window insets remain inherited.
/// AppKit reports points after layout and outside live-resize tracking.
/// A desktop pane has zero content insets.
pub fn pane(content: impl Component + 'static) -> impl FnOnce(&mut SetupContext) {
    move |ctx| mount_viewport(ctx, ContentBounds::ZERO, Box::new(content))
}

/// Mounts a [`pane`] given a scope and parent ID. With a setup context,
/// use [`host_child`] with [`pane`]. Attach and size the view on the UI
/// thread and retain the handle until removal.
pub fn mount_pane(
    scope: &kale_core::ReactiveScope,
    parent: ComponentId,
    content: impl Component + 'static,
) -> crate::widgets::HostedView<Retained<NSView>> {
    crate::widgets::HostedView::new(scope, parent, &super::VIEW_REGISTRY_KEY, pane(content))
}

pub(super) fn mount_page(ctx: &mut SetupContext, content: BoxedComponent) {
    let initial = ctx
        .use_context(&CONTENT_BOUNDS)
        .map(|signal| signal.read())
        .unwrap_or_default();
    mount_viewport(ctx, initial, content);
}

fn mount_viewport(ctx: &mut SetupContext, initial: ContentBounds, content: BoxedComponent) {
    NativeView::from_parts(
        |_| {
            let mtm = MainThreadMarker::new().expect("must run on the main thread");
            let host = MountHost::new(mtm, NSRect::ZERO);
            host.setAutoresizesSubviews(false);
            host
        },
        |host: Retained<MountHost>| host.into_super(),
        |_, _| {},
        Modifier::default(),
        &super::VIEW_REGISTRY_KEY,
    )
    .bind_setup(move |host, ctx| {
        MountHost::provide_content_bounds(&host, ctx, initial);
        ctx.set_static_context(&crate::widgets::CONTENT_INSETS, Default::default());
        let current_view = ctx.create_signal(None);
        ctx.set_static_context(
            &super::VIEW_REGISTRY_KEY,
            Rc::new(WindowViewRegistry {
                current_view: current_view.clone(),
            }) as Rc<dyn NativeViewRegistry<_>>,
        );
        ctx.boxed_child(content);
        ctx.create_effect(move |_, _| {
            host.set_content(current_view.read().map(|(view, modifier)| {
                let padding = modifier.get_paddings().read().unwrap_or_default();
                (view, padding)
            }));
        });
    })
    .setup_in_component(ctx);
}

impl NativeViewRegistry<Retained<NSView>> for WindowViewRegistry {
    fn update_view(&self, _component_id: ComponentId, view: Retained<NSView>, modifier: Modifier) {
        self.current_view.update(Some((view, modifier)));
    }

    fn clear_view(&self, _component_id: ComponentId, view: Retained<NSView>) {
        if self.current_view.read().as_ref().map(|s| &s.0) == Some(&view) {
            self.current_view.update(None);
        }
    }
}

impl Component for Window {
    fn setup(self: Box<Self>, ctx: &mut SetupContext) {
        ctx.provide_context(&crate::widgets::WINDOW_INSETS, Default::default());
        ctx.set_static_context(&crate::widgets::CONTENT_INSETS, Default::default());
        let toast = crate::widgets::provide_toast(ctx);
        ctx.child(crate::widgets::ToastHost::<super::platform::AppKit>::new(
            toast,
        ));
        let Self {
            title,
            child,
            initial_size: (initial_width, initial_height),
            on_input,
            on_close_request,
            mut desktop,
            color_scheme_override,
            ..
        } = *self;

        let mtm = MainThreadMarker::new().expect("must be on main thread");
        provide_locale(ctx, mtm);
        let delegate = AppWindowDelegate::new(mtm, on_close_request);
        let rect = NSRect::new(
            NSPoint::new(0.0, 0.0),
            NSSize::new(initial_width.into(), initial_height.into()),
        );
        let style =
            NSWindowStyleMask::Titled | NSWindowStyleMask::Closable | NSWindowStyleMask::Resizable;
        let window = KaleWindow::alloc(mtm).set_ivars(KaleWindowState {
            on_input: RefCell::new(on_input),
            last_key_down: Cell::new(None),
        });
        let window: Retained<KaleWindow> = unsafe {
            msg_send![super(window), initWithContentRect: rect, styleMask: style, backing: NSBackingStoreType::Buffered, defer: false]
        };

        // Kale retains the window until component cleanup, including after
        // AppKit has already accepted a user-initiated close.
        unsafe { window.setReleasedWhenClosed(false) };
        desktop.bind_min_size(ctx, {
            let window = window.clone();
            let delegate = delegate.clone();
            move |size| {
                if delegate.ivars().closed.get() {
                    return;
                }
                let min = NSSize::new(size.width.into(), size.height.into());
                window.setContentMinSize(min);
                let current = window.contentRectForFrameRect(window.frame()).size;
                if current.width < min.width || current.height < min.height {
                    window.setContentSize(NSSize::new(
                        current.width.max(min.width),
                        current.height.max(min.height),
                    ));
                }
            }
        });
        if window.ivars().on_input.borrow().is_some() {
            window.setAcceptsMouseMovedEvents(true);
        }
        let open_count = OPEN_WINDOWS.with(|count| {
            let next = count.get() + 1;
            count.set(next);
            next
        });
        super::tray::on_window_count_changed(open_count);
        window.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
        window.center();
        window.makeKeyAndOrderFront(None);
        let report = desktop.bind_focus(ctx, {
            let window = window.clone();
            let delegate = delegate.clone();
            move || {
                if !delegate.ivars().closed.get() {
                    NSApplication::sharedApplication(mtm).activate();
                    if window.isMiniaturized() {
                        window.deminiaturize(None);
                    }
                    window.makeKeyAndOrderFront(None);
                }
            }
        });
        delegate.ivars().report_focus.replace(report);
        delegate.report_focus(window.isKeyWindow());
        ctx.on_cleanup({
            let window = window.clone();
            move || {
                super::menu_bar::on_window_closed(Retained::as_ptr(&window) as usize);
                window.ivars().on_input.take();
                window.setDelegate(None);
                if !delegate.ivars().closed.replace(true) {
                    let remaining = OPEN_WINDOWS.with(|count| {
                        let next = count.get().saturating_sub(1);
                        count.set(next);
                        next
                    });
                    super::tray::on_window_count_changed(remaining);
                    window.close();
                }
                drop(delegate);
            }
        });
        ctx.set_static_context(&HOST_WINDOW, window.clone().into_super());
        if let Some(scheme_override) = color_scheme_override {
            let override_signal =
                ctx.provide_context(&crate::appkit::appearance::APPEARANCE_OVERRIDE, None);
            let window = window.clone();
            ctx.create_effect(move |_, _| {
                let overridden = scheme_override.read();
                override_signal.update_if_changes(overridden);
                let appearance =
                    overridden.and_then(crate::appkit::appearance::appearance_for_scheme);
                window.setAppearance(appearance.as_deref());
            });
        }
        crate::appkit::appearance::watch(
            ctx,
            window.clone().into_super().into_super().into_super(),
            {
                let window = window.clone();
                move || window.effectiveAppearance()
            },
        );

        let host = MountHost::with_constraints(mtm, rect, true);
        host.setAutoresizesSubviews(false);
        window.setContentView(Some(&host));
        super::file_picker::provide_host(ctx, &host);
        if let Some(content_layout_guide) = window
            .contentLayoutGuide()
            .and_then(|guide| guide.downcast::<NSLayoutGuide>().ok())
        {
            host.setTranslatesAutoresizingMaskIntoConstraints(false);
            let leading = host
                .leadingAnchor()
                .constraintEqualToAnchor(&content_layout_guide.leadingAnchor());
            let trailing = host
                .trailingAnchor()
                .constraintEqualToAnchor(&content_layout_guide.trailingAnchor());
            let top = host
                .topAnchor()
                .constraintEqualToAnchor(&content_layout_guide.topAnchor());
            let bottom = host
                .bottomAnchor()
                .constraintEqualToAnchor(&content_layout_guide.bottomAnchor());
            let constraints = NSArray::from_retained_slice(&[leading, trailing, top, bottom]);
            NSLayoutConstraint::activateConstraints(&constraints);
        }
        MountHost::provide_content_bounds(
            &host,
            ctx,
            ContentBounds::sanitized(initial_width, initial_height),
        );
        host.provide_shortcuts(ctx);

        let current_view = ctx.create_signal(None);
        let registry = WindowViewRegistry {
            current_view: current_view.clone(),
        };

        ctx.set_context(
            &super::VIEW_REGISTRY_KEY,
            (Rc::new(registry) as Rc<dyn NativeViewRegistry<_>>).into_signal(),
        );

        ctx.boxed_child(child);

        {
            let host = host.clone();
            ctx.create_effect(move |_, _| {
                host.set_content(current_view.read().map(|(view, modifier)| {
                    let padding = modifier.get_paddings().read().unwrap_or_default();
                    (view, padding)
                }));
            });
        }

        #[cfg(debug_assertions)]
        maybe_schedule_screenshot(&window);

        ctx.create_effect(move |_, _| {
            window.setTitle(&NSString::from_str(&title.read()));
        });
    }
}

#[cfg(debug_assertions)]
fn maybe_schedule_screenshot(window: &Retained<KaleWindow>) {
    let Ok(path) = std::env::var("KALE_APPKIT_SCREENSHOT") else {
        return;
    };
    let window = window.clone().into_super();
    let block = block2::RcBlock::new(move |_timer: std::ptr::NonNull<NSTimer>| {
        let target_window = window.attachedSheet().unwrap_or_else(|| window.clone());
        if let Some(view) = target_window.contentView() {
            let bounds = view.bounds();
            if let Some(rep) = view.bitmapImageRepForCachingDisplayInRect(bounds) {
                view.cacheDisplayInRect_toBitmapImageRep(bounds, &rep);
                let empty = NSDictionary::new();
                if let Some(data) = unsafe {
                    rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &empty)
                } {
                    let bytes = unsafe { data.as_bytes_unchecked() };
                    let _ = std::fs::write(&path, bytes);
                }
            }
        }
        crate::appkit::stop_app();
    });
    let delay_secs = std::env::var("KALE_APPKIT_SCREENSHOT_DELAY_MS")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .map(|ms| ms as f64 / 1000.0)
        .unwrap_or(0.6);
    let _timer =
        unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(delay_secs, false, &block) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_bottom_left_window_point_to_content_top_left() {
        let content = NSRect::new(NSPoint::new(10.0, 20.0), NSSize::new(400.0, 300.0));
        assert_eq!(
            content_top_left(NSPoint::new(10.0, 320.0), content),
            Point::new(0.0, 0.0)
        );
        assert_eq!(
            content_top_left(NSPoint::new(60.0, 220.0), content),
            Point::new(50.0, 100.0)
        );
    }

    #[test]
    fn scroll_wheel_delta_inverts_axes_and_skips_zero_stop_events() {
        assert_eq!(scroll_wheel_delta(0.0, 0.0), None);
        assert_eq!(scroll_wheel_delta(-2.5, -4.0), Some(Point::new(2.5, 4.0)));
        assert_eq!(scroll_wheel_delta(0.0, 3.0), Some(Point::new(0.0, -3.0)));
    }
}
