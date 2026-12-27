//! On iOS a `Window` is a `UIWindow` for the connected `UIWindowScene`, with a
//! root view controller whose view hosts the content inside the safe area.
//! The initial size is ignored: the window always fills the scene.

use crate::widgets::{
    COLOR_SCHEME, CONTENT_BOUNDS, CONTENT_INSETS, ColorScheme, CommonModifiers, CommonWindow,
    ContentBounds, EdgeInsets, InputEvent, InputHandler, Key, KeyModifiers, Modifier, NativeView,
    NativeViewRegistry, Point, PointerPhase, SHORTCUT_REGISTRY, ShortcutRegistry, WINDOW_INSETS,
    WindowInsets,
};
use kale_core::{
    BoxedComponent, Component, ComponentId, ContextKey, SetupContext, Signal, StoredSignal,
};
use objc2::rc::{Retained, Weak};
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{
    NSArray, NSDefaultRunLoopMode, NSNotification, NSNotificationCenter, NSObjectProtocol,
    NSRunLoop, NSString, NSValue,
};
use objc2_ui_kit::{
    UIColor, UIEvent, UIKeyModifierFlags, UIKeyboardFrameEndUserInfoKey, UIKeyboardHIDUsage,
    UIKeyboardWillChangeFrameNotification, UIKeyboardWillHideNotification, UIPressPhase,
    UIPressesEvent, UITouchPhase, UITraitCollection, UITraitEnvironment,
    UIUserInterfaceLayoutDirection, UIUserInterfaceStyle, UIView, UIViewController, UIWindow,
};
use std::cell::{Cell, OnceCell, RefCell};
use std::ptr::NonNull;
use std::rc::Rc;

define_class!(
    #[unsafe(super(UIWindow))]
    #[thread_kind = MainThreadOnly]
    #[name = "KaleSceneWindow"]
    #[ivars = RefCell<Option<InputHandler>>]
    struct SceneWindow;

    impl SceneWindow {
        #[unsafe(method(sendEvent:))]
        fn send_event(&self, event: &UIEvent) {
            if self.ivars().borrow().is_some() {
                self.report_input(event);
            }
            unsafe { let _: () = msg_send![super(self), sendEvent: event]; }
        }
    }
);

impl SceneWindow {
    fn emit(&self, input: InputEvent) -> bool {
        let Some(handler) = self.ivars().borrow().clone() else {
            return false;
        };
        handler(input);
        true
    }

    fn report_input(&self, event: &UIEvent) {
        if let Some(touches) = event.touchesForWindow(self) {
            for touch in touches.iter() {
                let phase = match touch.phase() {
                    UITouchPhase::Began => PointerPhase::Down,
                    UITouchPhase::Moved | UITouchPhase::RegionMoved => PointerPhase::Move,
                    UITouchPhase::Ended => PointerPhase::Up,
                    UITouchPhase::Cancelled => PointerPhase::Cancel,
                    _ => continue,
                };
                let point = touch.locationInView(Some(self));
                if !self.emit(InputEvent::Pointer {
                    phase,
                    position: Point::new(point.x as f32, point.y as f32),
                    id: Retained::as_ptr(&touch) as usize,
                    button: None,
                }) {
                    return;
                }
            }
        }
        if let Some(presses) = event.downcast_ref::<UIPressesEvent>() {
            for press in presses.allPresses().iter() {
                let pressed = match press.phase() {
                    UIPressPhase::Began => true,
                    UIPressPhase::Ended | UIPressPhase::Cancelled => false,
                    _ => continue,
                };
                let Some(key) = press.key(self.mtm()) else {
                    continue;
                };
                let flags = key.modifierFlags();
                let code = key.keyCode();
                if !self.emit(InputEvent::Key {
                    key: match code {
                        UIKeyboardHIDUsage::KeyboardEscape => Some(Key::Escape),
                        UIKeyboardHIDUsage::KeyboardReturnOrEnter
                        | UIKeyboardHIDUsage::KeypadEnter => Some(Key::Enter),
                        UIKeyboardHIDUsage::KeyboardDeleteOrBackspace => Some(Key::Backspace),
                        UIKeyboardHIDUsage::KeyboardTab => Some(Key::Tab),
                        _ => Key::from_characters(&key.charactersIgnoringModifiers().to_string()),
                    },
                    code: code.0 as u32,
                    modifiers: KeyModifiers {
                        primary: flags.contains(UIKeyModifierFlags::Command),
                        shift: flags.contains(UIKeyModifierFlags::Shift),
                        alt: flags.contains(UIKeyModifierFlags::Alternate),
                    },
                    pressed,
                }) {
                    return;
                }
            }
        }
    }
}

pub type Window = CommonWindow<Retained<UIView>>;
static KEYBOARD_FRAME: ContextKey<Option<CGRect>> = ContextKey::new();

#[derive(Default)]
struct RootState {
    content: RefCell<Option<(Retained<UIView>, EdgeInsets)>>,
    scheme: OnceCell<StoredSignal<ColorScheme>>,
    direction: OnceCell<StoredSignal<crate::widgets::LayoutDirection>>,
    window_insets: OnceCell<StoredSignal<WindowInsets>>,
    content_insets: OnceCell<StoredSignal<WindowInsets>>,
    content_bounds: OnceCell<StoredSignal<ContentBounds>>,
    pending_bounds: Cell<Option<ContentBounds>>,
    keyboard_frame: Cell<Option<CGRect>>,
    edge_to_edge: bool,
}

define_class!(
    // SAFETY: UIView has no subclassing requirements and this class does not
    // implement Drop.
    #[unsafe(super(UIView))]
    #[thread_kind = MainThreadOnly]
    #[name = "KaleRootView"]
    #[ivars = RootState]
    struct RootView;

    unsafe impl NSObjectProtocol for RootView {}

    impl RootView {
        #[unsafe(method(layoutSubviews))]
        fn layout_subviews(&self) {
            unsafe {
                let _: () = msg_send![super(self), layoutSubviews];
            }
            self.update_insets();
            self.layout_content();
            self.schedule_content_bounds();
        }

        #[unsafe(method(publishContentBounds:))]
        fn publish_content_bounds(&self, _: Option<&AnyObject>) {
            if let Some(bounds) = self.ivars().pending_bounds.take()
                && let Some(signal) = self.ivars().content_bounds.get()
            {
                signal.update_if_changes(bounds);
            }
        }

        #[unsafe(method(traitCollectionDidChange:))]
        fn traits_changed(&self, previous: Option<&UITraitCollection>) {
            unsafe { let _: () = msg_send![super(self), traitCollectionDidChange: previous]; }
            if let Some(scheme) = self.ivars().scheme.get() {
                scheme.update_if_changes(self.color_scheme());
            }
            if let Some(direction) = self.ivars().direction.get() {
                direction.update_if_changes(self.layout_direction());
            }
        }

        #[unsafe(method(safeAreaInsetsDidChange))]
        fn safe_area_insets_did_change(&self) {
            unsafe {
                let _: () = msg_send![super(self), safeAreaInsetsDidChange];
            }
            self.update_insets();
            self.setNeedsLayout();
        }
    }
);

impl RootView {
    fn new(mtm: MainThreadMarker, edge_to_edge: bool) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(RootState {
            edge_to_edge,
            ..RootState::default()
        });
        unsafe { msg_send![super(this), init] }
    }

    fn color_scheme(&self) -> ColorScheme {
        if unsafe { self.traitCollection().userInterfaceStyle() } == UIUserInterfaceStyle::Dark {
            ColorScheme::Dark
        } else {
            ColorScheme::Light
        }
    }

    fn layout_direction(&self) -> crate::widgets::LayoutDirection {
        if self.effectiveUserInterfaceLayoutDirection()
            == UIUserInterfaceLayoutDirection::RightToLeft
        {
            crate::widgets::LayoutDirection::Rtl
        } else {
            crate::widgets::LayoutDirection::Ltr
        }
    }

    fn provide_configuration(&self, ctx: &SetupContext) {
        crate::apple::provide_locale(ctx);
        let _ = self
            .ivars()
            .direction
            .set(ctx.provide_context(&crate::widgets::LAYOUT_DIRECTION, self.layout_direction()));
        let _ = self
            .ivars()
            .scheme
            .set(ctx.provide_context(&COLOR_SCHEME, self.color_scheme()));
    }

    fn provide_content_insets(&self, ctx: &SetupContext) {
        let _ = self
            .ivars()
            .content_insets
            .set(ctx.provide_context(&CONTENT_INSETS, WindowInsets::default()));
        self.update_insets();
    }

    fn current_content_bounds(&self) -> ContentBounds {
        let bounds = self.bounds();
        let safe = self.safeAreaInsets();
        let safe_inset = |value| {
            if self.ivars().edge_to_edge {
                0.0
            } else {
                value
            }
        };
        let width = (bounds.size.width - safe_inset(safe.left) - safe_inset(safe.right)).max(0.0);
        let height = (bounds.size.height - safe_inset(safe.top) - safe_inset(safe.bottom)).max(0.0);
        ContentBounds::sanitized(width as f32, height as f32)
    }

    fn schedule_content_bounds(&self) {
        let bounds = self.current_content_bounds();
        if bounds.width > 0.0
            && bounds.height > 0.0
            && self.ivars().pending_bounds.replace(Some(bounds)).is_none()
        {
            // Publish outside layoutSubviews so subscribers switching layout
            // branches never mutate UIKit's view hierarchy mid-layout.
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
        let _ = host.ivars().content_bounds.set(signal);
        let host = host.clone();
        ctx.on_cleanup(move || {
            host.ivars().pending_bounds.set(None);
            // SAFETY: Cancels the same selector queued on the main run loop.
            unsafe {
                NSRunLoop::currentRunLoop().cancelPerformSelector_target_argument(
                    sel!(publishContentBounds:),
                    host.as_ref(),
                    None,
                );
            }
        });
    }

    fn provide_window_insets(&self, ctx: &SetupContext) {
        let _ = self
            .ivars()
            .window_insets
            .set(ctx.provide_context(&WINDOW_INSETS, WindowInsets::default()));
        self.provide_content_insets(ctx);
        let keyboard = ctx.provide_context(&KEYBOARD_FRAME, None);
        let center = NSNotificationCenter::defaultCenter();
        let weak = Weak::from(self);
        let changed = block2::RcBlock::new({
            let keyboard = keyboard.clone();
            move |notification: NonNull<NSNotification>| {
                let Some(root) = weak.load() else { return };
                let notification = unsafe { notification.as_ref() };
                let frame = notification
                    .userInfo()
                    .and_then(|info| info.objectForKey(unsafe { UIKeyboardFrameEndUserInfoKey }))
                    .and_then(|value| value.downcast::<NSValue>().ok())
                    .map(|value| unsafe { msg_send![&*value, CGRectValue] });
                // Every observer runs on the main queue. A scene without the
                // active key window should never acquire another scene's keyboard.
                if root.window().is_some_and(|window| window.isKeyWindow()) {
                    root.ivars().keyboard_frame.set(frame);
                    root.update_insets();
                    keyboard.update_if_changes(frame);
                }
            }
        });
        let weak = Weak::from(self);
        let hidden = block2::RcBlock::new(move |_: NonNull<NSNotification>| {
            if let Some(root) = weak.load() {
                root.ivars().keyboard_frame.set(None);
                root.update_insets();
                keyboard.update_if_changes(None);
            }
        });
        // UIKit posts these notifications on the main thread, as required by
        // the weak references and the reactive scope captured by the blocks.
        let (changed, hidden) = unsafe {
            (
                center.addObserverForName_object_queue_usingBlock(
                    Some(UIKeyboardWillChangeFrameNotification),
                    None,
                    None,
                    &changed,
                ),
                center.addObserverForName_object_queue_usingBlock(
                    Some(UIKeyboardWillHideNotification),
                    None,
                    None,
                    &hidden,
                ),
            )
        };
        ctx.on_cleanup(move || unsafe {
            let _: () = msg_send![&*center, removeObserver: &*changed];
            let _: () = msg_send![&*center, removeObserver: &*hidden];
        });
    }

    fn update_insets(&self) {
        let safe = self.safeAreaInsets();
        let keyboard_bottom = self
            .ivars()
            .keyboard_frame
            .get()
            .zip(self.window())
            .filter(|(_, window)| window.isKeyWindow())
            .map_or(0, |(frame, window)| {
                let frame = window.convertRect_fromWindow(frame, None);
                let frame = self.convertRect_fromView(frame, Some(&window));
                let bounds = self.bounds();
                let bottom = bounds.origin.y + bounds.size.height;
                let right = bounds.origin.x + bounds.size.width;
                if frame.origin.x >= right
                    || frame.origin.x + frame.size.width <= bounds.origin.x
                    || frame.origin.y + frame.size.height < bottom
                {
                    return 0;
                }
                (bottom - frame.origin.y)
                    .clamp(0.0, bounds.size.height)
                    .round() as usize
            });
        let insets = WindowInsets {
            safe_area: EdgeInsets {
                left: safe.left.round() as usize,
                top: safe.top.round() as usize,
                right: safe.right.round() as usize,
                bottom: safe.bottom.round() as usize,
            },
            ime: EdgeInsets {
                bottom: keyboard_bottom,
                ..Default::default()
            },
        };
        if let Some(signal) = self.ivars().window_insets.get() {
            signal.update_if_changes(insets);
        }
        if let Some(signal) = self.ivars().content_insets.get() {
            let padding = if self.ivars().edge_to_edge {
                EdgeInsets::default()
            } else {
                insets.safe_area
            };
            signal.update_if_changes(insets.after_padding(padding));
        }
    }

    fn set_content(&self, content: Option<(Retained<UIView>, EdgeInsets)>) {
        let old = self.ivars().content.replace(content.clone());
        if let Some((old, _)) = old
            && content.as_ref().is_none_or(|(new, _)| new != &old)
        {
            old.removeFromSuperview();
        }
        if let Some((view, _)) = &content {
            self.addSubview(view);
        }
        self.setNeedsLayout();
    }

    /// Fills the safe area, minus the content's padding modifier.
    fn layout_content(&self) {
        let Some((view, padding)) = self.ivars().content.borrow().clone() else {
            return;
        };

        let bounds = self.bounds();
        let safe = self.safeAreaInsets();
        let safe_inset = |value| {
            if self.ivars().edge_to_edge {
                0.0
            } else {
                value
            }
        };
        let left = safe_inset(safe.left) + padding.left as f64;
        let top = safe_inset(safe.top) + padding.top as f64;
        let right = safe_inset(safe.right) + padding.right as f64;
        let bottom = safe_inset(safe.bottom) + padding.bottom as f64;

        view.setFrame(CGRect::new(
            CGPoint::new(bounds.origin.x + left, bounds.origin.y + top),
            CGSize::new(
                (bounds.size.width - left - right).max(0.0),
                (bounds.size.height - top - bottom).max(0.0),
            ),
        ));
    }
}

struct WindowViewRegistry {
    current_view: StoredSignal<Option<(Retained<UIView>, Modifier)>>,
}

pub use crate::apple::app_loop::MountedView;

/// Mounts a reactive subtree inside a native UIView, such as the view of an
/// existing UIViewController. Call on the main thread.
pub fn mount_view(parent: &UIView, setup: impl FnOnce(&mut SetupContext)) -> MountedView {
    let mtm = MainThreadMarker::new().expect("mount_view must run on the main thread");
    let host = RootView::new(mtm, false);
    host.setFrame(parent.bounds());
    host.setAutoresizingMask(
        objc2_ui_kit::UIViewAutoresizing::FlexibleWidth
            | objc2_ui_kit::UIViewAutoresizing::FlexibleHeight,
    );
    parent.addSubview(&host);
    MountedView::new(mtm, |ctx| {
        ctx.on_cleanup({
            let host = host.clone();
            move || host.removeFromSuperview()
        });
        host.provide_configuration(ctx);
        host.provide_window_insets(ctx);
        RootView::provide_content_bounds(&host, ctx, host.current_content_bounds());
        let current_view = install_registry(ctx);
        setup(ctx);
        bind_root_view(ctx, host, current_view);
    })
}

/// Mounts a hosted navigation or tab page in its own UIKit viewport.
pub(super) fn mount_page(ctx: &mut SetupContext, edge_to_edge: bool, content: BoxedComponent) {
    NativeView::from_parts(
        move |_| {
            let mtm = MainThreadMarker::new().expect("must run on the main thread");
            RootView::new(mtm, edge_to_edge)
        },
        |host: Retained<RootView>| host.into_super(),
        |_, _| {},
        Modifier::default(),
        &super::VIEW_REGISTRY_KEY,
    )
    .bind_setup(move |host, ctx| {
        host.provide_content_insets(ctx);
        let inherited = ctx
            .use_context(&CONTENT_BOUNDS)
            .map(|signal| signal.read())
            .unwrap_or_default();
        RootView::provide_content_bounds(&host, ctx, inherited);
        if let Some(keyboard) = ctx.use_context(&KEYBOARD_FRAME) {
            let host = host.clone();
            ctx.create_effect(move |_, _| {
                host.ivars().keyboard_frame.set(keyboard.read());
                host.update_insets();
            });
        }
        let current_view = install_registry(ctx);
        ctx.boxed_child(content);
        bind_root_view(ctx, host, current_view);
    })
    .setup_in_component(ctx);
}

impl NativeViewRegistry<Retained<UIView>> for WindowViewRegistry {
    fn update_view(&self, _component_id: ComponentId, view: Retained<UIView>, modifier: Modifier) {
        self.current_view.update(Some((view, modifier)));
    }

    fn clear_view(&self, _component_id: ComponentId, view: Retained<UIView>) {
        if self.current_view.read().as_ref().map(|s| &s.0) == Some(&view) {
            self.current_view.update(None);
        }
    }
}

impl Component for Window {
    fn setup(self: Box<Self>, ctx: &mut SetupContext) {
        let Self {
            title,
            child,
            initial_size,
            on_input,
            edge_to_edge,
            color_scheme_override,
            ..
        } = *self;
        tracing::debug!(
            ?initial_size,
            "a UIWindow always fills its scene; size ignored"
        );

        let mtm = MainThreadMarker::new().expect("must be on main thread");
        let toast = crate::widgets::provide_toast(ctx);
        ctx.child(crate::widgets::ToastHost::<super::platform::UIKit>::new(
            toast,
        ));
        let scene = super::window_scene(ctx);

        let root_view = RootView::new(mtm, edge_to_edge);
        root_view.setBackgroundColor(Some(&UIColor::systemBackgroundColor()));

        let controller = UIViewController::new(mtm);
        controller.setView(Some(&root_view));

        let window = SceneWindow::alloc(mtm).set_ivars(RefCell::new(on_input));
        let window: Retained<SceneWindow> =
            unsafe { msg_send![super(window), initWithWindowScene: &*scene] };
        window.setRootViewController(Some(&controller));
        if let Some(scheme_override) = color_scheme_override {
            let window = window.clone();
            ctx.create_effect(move |_, _| {
                let style = match scheme_override.read() {
                    None => UIUserInterfaceStyle::Unspecified,
                    Some(ColorScheme::Light) => UIUserInterfaceStyle::Light,
                    Some(ColorScheme::Dark) => UIUserInterfaceStyle::Dark,
                };
                window.setOverrideUserInterfaceStyle(style);
            });
        }
        window.makeKeyAndVisible();

        // The scene does not retain its windows; this component does.
        ctx.on_cleanup({
            let window = window.clone();
            move || {
                window.ivars().take();
                window.setHidden(true);
                window.setRootViewController(None);
            }
        });

        root_view.provide_configuration(ctx);
        root_view.provide_window_insets(ctx);
        let initial_size = window.bounds().size;
        RootView::provide_content_bounds(
            &root_view,
            ctx,
            ContentBounds::sanitized(initial_size.width as f32, initial_size.height as f32),
        );
        let current_view = install_registry(ctx);
        ctx.set_static_context(&SHORTCUT_REGISTRY, Rc::new(ShortcutRegistry::new()));
        ctx.boxed_child(child);
        bind_root_view(ctx, root_view, current_view);

        ctx.create_effect(move |_, _| {
            let title = NSString::from_str(&title.read());
            controller.setTitle(Some(&title));
            scene.setTitle(Some(&title));
        });
    }
}

fn install_registry(ctx: &SetupContext) -> StoredSignal<Option<(Retained<UIView>, Modifier)>> {
    let current_view = ctx.create_signal(None);
    ctx.set_static_context(
        &super::VIEW_REGISTRY_KEY,
        Rc::new(WindowViewRegistry {
            current_view: current_view.clone(),
        }) as Rc<dyn NativeViewRegistry<_>>,
    );
    current_view
}

fn bind_root_view(
    ctx: &SetupContext,
    root_view: Retained<RootView>,
    current_view: StoredSignal<Option<(Retained<UIView>, Modifier)>>,
) {
    ctx.create_effect(move |_, _| {
        let content = current_view.read().map(|(view, modifier)| {
            let padding = modifier.get_paddings().read().unwrap_or_default();
            (view, padding)
        });
        root_view.set_content(content);
    });
}
