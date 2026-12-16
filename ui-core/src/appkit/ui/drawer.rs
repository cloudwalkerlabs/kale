use super::flex::measure_view;
use crate::apple::action_target::ActionTarget;
use crate::widgets::{
    DrawerPlatform, LAYOUT_DIRECTION, LayoutDirection, NativeView, NavigationDrawer,
    mount_drawer_panes,
};
use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send, sel};
use objc2_app_kit::{
    NSButton, NSColor, NSControl, NSEvent, NSEventMask, NSEventModifierFlags, NSResponder,
    NSTextView, NSUserInterfaceLayoutDirection, NSView,
};
use objc2_core_foundation::{CGFloat, CGPoint, CGSize};
use objc2_foundation::{NSArray, NSObjectProtocol, NSRect, NSSize, NSString};
use reactive_core::{SetupContext, Signal};
use std::cell::{Cell, RefCell};
use std::ptr::NonNull;
use std::rc::Rc;
use taffy::{AvailableSpace, Size};

const MIN_SCRIM_WIDTH: CGFloat = 56.0;
const KEY_TAB: u16 = 48;
const KEY_ESCAPE: u16 = 53;

struct DrawerIvars {
    content: Retained<NSView>,
    scrim: Retained<NSButton>,
    drawer: Retained<NSView>,
    drawer_width: f32,
    open: Cell<bool>,
    rtl: Cell<bool>,
    on_dismiss: Rc<dyn Fn()>,
    previous_responder: RefCell<Option<Retained<NSResponder>>>,
    key_monitor: RefCell<Option<Retained<AnyObject>>>,
}

define_class!(
    #[unsafe(super(NSControl))]
    #[thread_kind = MainThreadOnly]
    #[name = "ReactiveDrawerView"]
    #[ivars = DrawerIvars]
    struct ReactiveDrawerView;

    unsafe impl NSObjectProtocol for ReactiveDrawerView {}

    impl ReactiveDrawerView {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(layout))]
        fn layout(&self) {
            unsafe {
                let _: () = msg_send![super(self), layout];
            }
            self.layout_panes();
        }

        #[unsafe(method(viewDidMoveToWindow))]
        fn view_did_move_to_window(&self) {
            unsafe {
                let _: () = msg_send![super(self), viewDidMoveToWindow];
            }
            if self.ivars().open.get() && self.window().is_some() {
                self.install_key_monitor();
                self.focus_drawer_in_window();
            } else if self.window().is_none() {
                self.remove_key_monitor();
            }
        }

        #[unsafe(method(intrinsicContentSize))]
        fn intrinsic_content_size(&self) -> NSSize {
            let size = measure_view(
                &self.ivars().content,
                Size::NONE,
                Size {
                    width: AvailableSpace::MaxContent,
                    height: AvailableSpace::MaxContent,
                },
            );
            NSSize::new(size.width as CGFloat, size.height as CGFloat)
        }

        #[unsafe(method(sizeThatFits:))]
        fn size_that_fits(&self, proposed: NSSize) -> NSSize {
            let space = |v: CGFloat| {
                if v > 0.0 && v < f32::MAX as CGFloat {
                    AvailableSpace::Definite(v as f32)
                } else {
                    AvailableSpace::MaxContent
                }
            };
            let size = measure_view(
                &self.ivars().content,
                Size::NONE,
                Size {
                    width: space(proposed.width),
                    height: space(proposed.height),
                },
            );
            NSSize::new(size.width as CGFloat, size.height as CGFloat)
        }

        #[unsafe(method(acceptsFirstResponder))]
        fn accepts_first_responder(&self) -> bool {
            self.ivars().open.get()
        }

        #[unsafe(method(accessibilityChildren))]
        fn accessibility_children(&self) -> *mut NSArray<AnyObject> {
            let array = if self.ivars().open.get() {
                let scrim: &AnyObject = self.ivars().scrim.as_ref();
                let drawer: &AnyObject = self.ivars().drawer.as_ref();
                NSArray::from_slice(&[scrim, drawer])
            } else {
                let content: &AnyObject = self.ivars().content.as_ref();
                NSArray::from_slice(&[content])
            };
            Retained::autorelease_return(array)
        }

        #[unsafe(method(cancelOperation:))]
        fn cancel_operation(&self, _sender: Option<&AnyObject>) {
            if self.ivars().open.get() {
                (self.ivars().on_dismiss)();
            }
        }
    }
);

impl ReactiveDrawerView {
    fn new(
        content: Retained<NSView>,
        drawer: Retained<NSView>,
        drawer_width: f32,
        on_dismiss: Rc<dyn Fn()>,
        mtm: MainThreadMarker,
    ) -> Retained<Self> {
        let scrim = NSButton::new(mtm);
        scrim.setTitle(&NSString::from_str(""));
        scrim.setBordered(false);
        scrim.setWantsLayer(true);
        if let Some(layer) = scrim.layer() {
            let bg = NSColor::colorWithSRGBRed_green_blue_alpha(0.0, 0.0, 0.0, 0.36);
            let cg = bg.CGColor();
            unsafe {
                let _: () = msg_send![&*layer, setBackgroundColor: &*cg];
            }
        }
        scrim.setHidden(true);
        let dismiss_cb = on_dismiss.clone();
        let target = ActionTarget::new(move |_| dismiss_cb(), mtm);
        unsafe {
            scrim.setTarget(Some(&target));
            scrim.setAction(Some(sel!(invoke:)));
        }
        ActionTarget::attach_to(target, &scrim);

        drawer.setHidden(true);
        drawer.setWantsLayer(true);
        if let Some(layer) = drawer.layer() {
            layer.setShadowOpacity(0.28);
            unsafe {
                let _: () = msg_send![&layer, setShadowRadius: 12.0_f64];
            }
        }

        let this = Self::alloc(mtm).set_ivars(DrawerIvars {
            content: content.clone(),
            scrim: scrim.clone(),
            drawer: drawer.clone(),
            drawer_width,
            open: Cell::new(false),
            rtl: Cell::new(false),
            on_dismiss,
            previous_responder: RefCell::new(None),
            key_monitor: RefCell::new(None),
        });
        let this: Retained<Self> = unsafe { msg_send![super(this), init] };
        this.addSubview(&content);
        this.addSubview(&scrim);
        this.addSubview(&drawer);
        this
    }

    fn set_rtl(&self, rtl: bool) {
        if self.ivars().rtl.replace(rtl) != rtl {
            self.setNeedsLayout(true);
        }
    }

    fn self_responder(&self) -> &NSResponder {
        let control: &NSControl = self.as_ref();
        let view: &NSView = control.as_ref();
        view.as_ref()
    }

    fn focus_drawer_in_window(&self) {
        let Some(window) = self.window() else {
            return;
        };
        let mut focusables = Vec::new();
        collect_focusable_views(&self.ivars().drawer, &mut focusables);
        for candidate in &focusables {
            if window.makeFirstResponder(Some(candidate.as_ref())) {
                return;
            }
        }
        let _ = window.makeFirstResponder(Some(self.self_responder()));
    }

    fn install_key_monitor(&self) {
        if self.ivars().key_monitor.borrow().is_some() {
            return;
        }
        let this = self.retain();
        let block = RcBlock::new(move |event_ptr: NonNull<NSEvent>| -> *mut NSEvent {
            let event = unsafe { event_ptr.as_ref() };
            if !this.ivars().open.get() || this.isHiddenOrHasHiddenAncestor() {
                return event_ptr.as_ptr();
            }
            let Some(window) = this.window() else {
                return event_ptr.as_ptr();
            };
            if event.window(this.mtm()).as_deref() != Some(&window) {
                return event_ptr.as_ptr();
            }

            let key_code = event.keyCode();
            if key_code == KEY_ESCAPE {
                (this.ivars().on_dismiss)();
                return std::ptr::null_mut();
            }

            if key_code == KEY_TAB {
                let mut focusables = Vec::new();
                collect_focusable_views(&this.ivars().drawer, &mut focusables);
                if focusables.is_empty() {
                    let _ = window.makeFirstResponder(Some(this.self_responder()));
                    return std::ptr::null_mut();
                }
                let reverse = event.modifierFlags().contains(NSEventModifierFlags::Shift);
                let current_idx = window.firstResponder().and_then(|resp| {
                    focusables
                        .iter()
                        .position(|v| responder_is_inside(&resp, v))
                });
                let next_idx = match (current_idx, reverse) {
                    (Some(i), false) => (i + 1) % focusables.len(),
                    (Some(0), true) => focusables.len() - 1,
                    (Some(i), true) => i - 1,
                    (None, false) => 0,
                    (None, true) => focusables.len() - 1,
                };
                let _ = window.makeFirstResponder(Some(focusables[next_idx].as_ref()));
                return std::ptr::null_mut();
            }

            // If focus somehow landed on a background view (including an NSTextView
            // or a reactively mounted control), pull it back into the drawer and
            // drop the key event so the background cannot be activated.
            if let Some(resp) = window.firstResponder()
                && responder_is_inside(&resp, &this.ivars().content)
            {
                this.focus_drawer_in_window();
                return std::ptr::null_mut();
            }

            event_ptr.as_ptr()
        });
        let monitor = unsafe {
            NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::KeyDown, &block)
        };
        *self.ivars().key_monitor.borrow_mut() = monitor;
    }

    fn remove_key_monitor(&self) {
        if let Some(monitor) = self.ivars().key_monitor.borrow_mut().take() {
            unsafe {
                NSEvent::removeMonitor(&monitor);
            }
        }
    }

    fn set_open(&self, should_open: bool) {
        let was_open = self.ivars().open.replace(should_open);
        if was_open == should_open {
            return;
        }
        if should_open {
            if let Some(window) = self.window() {
                *self.ivars().previous_responder.borrow_mut() = window.firstResponder();
            }
            self.ivars().scrim.setHidden(false);
            self.ivars().drawer.setHidden(false);
            self.setNeedsLayout(true);
            if self.window().is_some() {
                self.install_key_monitor();
                self.focus_drawer_in_window();
            }
        } else {
            self.remove_key_monitor();
            self.ivars().scrim.setHidden(true);
            self.ivars().drawer.setHidden(true);
            let prev = self.ivars().previous_responder.borrow_mut().take();
            if let (Some(window), Some(responder)) = (self.window(), prev) {
                let _ = window.makeFirstResponder(Some(&responder));
            }
        }
    }

    fn layout_panes(&self) {
        let bounds = self.bounds();
        self.ivars().content.setFrame(bounds);
        self.ivars().scrim.setFrame(bounds);

        let max_w = (bounds.size.width - MIN_SCRIM_WIDTH).max(1.0);
        let drawer_w = (self.ivars().drawer_width as CGFloat).min(max_w);
        let is_rtl = self.ivars().rtl.get()
            || self.userInterfaceLayoutDirection() == NSUserInterfaceLayoutDirection::RightToLeft;
        let x = if is_rtl {
            bounds.size.width - drawer_w
        } else {
            0.0
        };
        self.ivars().drawer.setFrame(NSRect::new(
            CGPoint::new(x, 0.0),
            CGSize::new(drawer_w, bounds.size.height),
        ));
    }
}

fn collect_focusable_views(view: &NSView, out: &mut Vec<Retained<NSView>>) {
    if view.isHidden() {
        return;
    }
    let is_focusable = if let Some(control) = view.downcast_ref::<NSControl>() {
        control.isEnabled() && !control.refusesFirstResponder() && view.acceptsFirstResponder()
    } else if let Some(text_view) = view.downcast_ref::<NSTextView>() {
        (text_view.isEditable() || text_view.isSelectable()) && view.acceptsFirstResponder()
    } else {
        false
    };
    if is_focusable {
        out.push(view.retain());
    }
    for subview in view.subviews() {
        collect_focusable_views(&subview, out);
    }
}

fn responder_is_inside(responder: &NSResponder, ancestor: &NSView) -> bool {
    let Some(view) = responder.downcast_ref::<NSView>() else {
        return false;
    };
    view.isDescendantOf(ancestor)
}

impl DrawerPlatform for super::platform::AppKit {
    fn mount_drawer(ctx: &mut SetupContext, drawer: NavigationDrawer<Self>) {
        let mtm = MainThreadMarker::new().expect("must run on the main thread");
        let modifier = drawer.view_modifier();
        let open = drawer.open;
        let drawer_width = drawer.drawer_width;
        let content = drawer.content;
        let drawer_content = drawer.drawer;
        let layout_dir = ctx.use_context(&LAYOUT_DIRECTION);

        NativeView::from_parts(
            move |ctx| {
                let (content_host, drawer_host) =
                    mount_drawer_panes::<Self>(ctx, content, drawer_content);
                let content_view = content_host
                    .view()
                    .expect("drawer content Flex must register a root view");
                let drawer_view = drawer_host
                    .view()
                    .expect("drawer pane Flex must register a root view");

                let open_for_dismiss = open.clone();
                let on_dismiss: Rc<dyn Fn()> = Rc::new(move || {
                    open_for_dismiss.update_if_changes(false);
                });

                let view = ReactiveDrawerView::new(
                    content_view,
                    drawer_view,
                    drawer_width,
                    on_dismiss,
                    mtm,
                );

                if let Some(dir) = layout_dir {
                    let view = view.clone();
                    ctx.create_effect(move |_, _| {
                        view.set_rtl(dir.read() == LayoutDirection::Rtl);
                    });
                }

                {
                    let view = view.clone();
                    let open = open.clone();
                    ctx.create_effect(move |_, _| {
                        view.set_open(open.read());
                    });
                }

                {
                    let view = view.clone();
                    ctx.on_cleanup(move || {
                        view.remove_key_monitor();
                        drop(drawer_host);
                        drop(content_host);
                    });
                }

                view
            },
            |view: Retained<ReactiveDrawerView>| view.into_super().into_super(),
            |_, _| {},
            modifier,
            &super::VIEW_REGISTRY_KEY,
        )
        .setup_in_component(ctx);
    }
}
