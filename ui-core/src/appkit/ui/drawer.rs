use super::flex::measure_view;
use crate::apple::action_target::ActionTarget;
use crate::widgets::{
    DrawerPlatform, LAYOUT_DIRECTION, LayoutDirection, NativeView, NavigationDrawer,
    mount_drawer_panes,
};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSButton, NSColor, NSControl, NSResponder, NSUserInterfaceLayoutDirection, NSView,
};
use objc2_core_foundation::{CGFloat, CGPoint, CGSize};
use objc2_foundation::{NSObjectProtocol, NSRect, NSSize, NSString};
use reactive_core::{SetupContext, Signal};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use taffy::{AvailableSpace, Size};

const MIN_SCRIM_WIDTH: CGFloat = 56.0;

struct DrawerIvars {
    content: Retained<NSView>,
    scrim: Retained<NSButton>,
    drawer: Retained<NSView>,
    drawer_width: f32,
    open: Cell<bool>,
    rtl: Cell<bool>,
    on_dismiss: Rc<dyn Fn()>,
    previous_responder: RefCell<Option<Retained<NSResponder>>>,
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
            unsafe {
                let cg: *const AnyObject = msg_send![&bg, CGColor];
                let _: () = msg_send![&layer, setBackgroundColor: cg];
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
            self.layoutSubtreeIfNeeded();
            if let Some(window) = self.window() {
                let target: &NSResponder = unsafe { self.ivars().drawer.nextValidKeyView() }
                    .map(|_| self.ivars().drawer.as_ref())
                    .unwrap_or_else(|| {
                        let control: &NSControl = self.as_ref();
                        let view: &NSView = control.as_ref();
                        view.as_ref()
                    });
                let _ = window.makeFirstResponder(Some(target));
            }
        } else {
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

                ctx.on_cleanup(move || {
                    drop(drawer_host);
                    drop(content_host);
                });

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
