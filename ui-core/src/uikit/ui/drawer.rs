use super::flex::measure_view;
use crate::apple::action_target::ActionTarget;
use crate::widgets::{
    DrawerPlatform, LAYOUT_DIRECTION, LayoutDirection, NativeView, NavigationDrawer,
    mount_drawer_panes,
};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_core_foundation::{CGFloat, CGPoint, CGRect, CGSize};
use objc2_foundation::NSObjectProtocol;
use objc2_ui_kit::{
    NSObjectUIAccessibility, UIAccessibilityFocusedElement, UIAccessibilityPostNotification,
    UIAccessibilityScreenChangedNotification, UIColor, UIControl, UIControlEvents,
    UISwipeGestureRecognizer, UISwipeGestureRecognizerDirection, UIUserInterfaceLayoutDirection,
    UIView,
};
use reactive_core::{SetupContext, Signal};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use taffy::{AvailableSpace, Size};

const MIN_SCRIM_WIDTH: CGFloat = 56.0;

struct DrawerIvars {
    content: Retained<UIView>,
    scrim: Retained<UIControl>,
    drawer_container: Retained<UIView>,
    drawer: Retained<UIView>,
    swipe_close: Retained<UISwipeGestureRecognizer>,
    drawer_width: f32,
    open: Cell<bool>,
    rtl: Cell<bool>,
    on_dismiss: Rc<dyn Fn()>,
    previous_a11y_focus: RefCell<Option<Retained<AnyObject>>>,
}

define_class!(
    #[unsafe(super(UIView))]
    #[thread_kind = MainThreadOnly]
    #[name = "ReactiveDrawerView"]
    #[ivars = DrawerIvars]
    struct ReactiveDrawerView;

    unsafe impl NSObjectProtocol for ReactiveDrawerView {}

    impl ReactiveDrawerView {
        #[unsafe(method(layoutSubviews))]
        fn layout_subviews(&self) {
            unsafe {
                let _: () = msg_send![super(self), layoutSubviews];
            }
            self.layout_panes();
        }

        #[unsafe(method(sizeThatFits:))]
        fn size_that_fits(&self, proposed: CGSize) -> CGSize {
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
            CGSize::new(size.width as CGFloat, size.height as CGFloat)
        }

        #[unsafe(method(intrinsicContentSize))]
        fn intrinsic_content_size(&self) -> CGSize {
            let size = measure_view(
                &self.ivars().content,
                Size::NONE,
                Size {
                    width: AvailableSpace::MaxContent,
                    height: AvailableSpace::MaxContent,
                },
            );
            CGSize::new(size.width as CGFloat, size.height as CGFloat)
        }

        /// Supports VoiceOver's standard two-finger Z-scrub gesture to dismiss
        /// the modal drawer even when drawer content has no Close button.
        #[unsafe(method(accessibilityPerformEscape))]
        fn accessibility_perform_escape(&self) -> bool {
            if self.ivars().open.get() {
                (self.ivars().on_dismiss)();
                true
            } else {
                false
            }
        }
    }
);

impl ReactiveDrawerView {
    fn new(
        content: Retained<UIView>,
        drawer: Retained<UIView>,
        drawer_width: f32,
        on_dismiss: Rc<dyn Fn()>,
        mtm: MainThreadMarker,
    ) -> Retained<Self> {
        let scrim = UIControl::new(mtm);
        scrim.setBackgroundColor(Some(&UIColor::colorWithWhite_alpha(0.0, 0.36)));
        scrim.setHidden(true);
        let dismiss_tap = on_dismiss.clone();
        let target = ActionTarget::new(move |_| dismiss_tap(), mtm);
        unsafe {
            scrim.addTarget_action_forControlEvents(
                Some(&target),
                sel!(invoke:),
                UIControlEvents::TouchUpInside,
            );
        }
        ActionTarget::attach_to(target, &scrim);

        let drawer_container = UIView::new(mtm);
        drawer_container.setHidden(true);
        drawer_container.setAccessibilityViewIsModal(true, mtm);
        let layer = drawer_container.layer();
        layer.setShadowOpacity(0.28);
        unsafe {
            let _: () = msg_send![&layer, setShadowRadius: 12.0_f64];
        }
        drawer_container.addSubview(&drawer);

        let swipe_close = UISwipeGestureRecognizer::new(mtm);
        swipe_close.setDirection(UISwipeGestureRecognizerDirection::Left);
        let dismiss_swipe = on_dismiss.clone();
        let swipe_target = ActionTarget::new(move |_| dismiss_swipe(), mtm);
        unsafe {
            swipe_close.addTarget_action(&swipe_target, sel!(invoke:));
        }
        ActionTarget::attach_to(swipe_target, &swipe_close);
        drawer_container.addGestureRecognizer(&swipe_close);

        let this = Self::alloc(mtm).set_ivars(DrawerIvars {
            content: content.clone(),
            scrim: scrim.clone(),
            drawer_container: drawer_container.clone(),
            drawer,
            swipe_close,
            drawer_width,
            open: Cell::new(false),
            rtl: Cell::new(false),
            on_dismiss,
            previous_a11y_focus: RefCell::new(None),
        });
        let this: Retained<Self> = unsafe { msg_send![super(this), init] };
        this.addSubview(&content);
        this.addSubview(&scrim);
        this.addSubview(&drawer_container);
        this
    }

    fn is_rtl(&self) -> bool {
        self.ivars().rtl.get()
            || self.effectiveUserInterfaceLayoutDirection()
                == UIUserInterfaceLayoutDirection::RightToLeft
    }

    fn sync_swipe_direction(&self) {
        let dir = if self.is_rtl() {
            UISwipeGestureRecognizerDirection::Right
        } else {
            UISwipeGestureRecognizerDirection::Left
        };
        self.ivars().swipe_close.setDirection(dir);
    }

    fn set_rtl(&self, rtl: bool) {
        if self.ivars().rtl.replace(rtl) != rtl {
            self.sync_swipe_direction();
            self.setNeedsLayout();
        }
    }

    fn set_open(&self, should_open: bool) {
        let was_open = self.ivars().open.replace(should_open);
        if was_open == should_open {
            return;
        }
        if should_open {
            // Capture the currently focused VoiceOver element (e.g. the toolbar
            // opener button) before hiding background accessibility elements.
            let focused = UIAccessibilityFocusedElement(None);
            *self.ivars().previous_a11y_focus.borrow_mut() = focused;
        }
        self.ivars()
            .content
            .setAccessibilityElementsHidden(should_open, self.mtm());
        self.ivars().scrim.setHidden(!should_open);
        self.ivars().drawer_container.setHidden(!should_open);
        self.setNeedsLayout();
        unsafe {
            if should_open {
                UIAccessibilityPostNotification(
                    UIAccessibilityScreenChangedNotification,
                    Some(self.ivars().drawer_container.as_ref()),
                );
            } else {
                let prev = self.ivars().previous_a11y_focus.borrow_mut().take();
                let target: &AnyObject = match prev.as_ref() {
                    Some(obj) => {
                        let attached = obj
                            .downcast_ref::<UIView>()
                            .map_or(true, |view| view.window().is_some());
                        if attached {
                            &**obj
                        } else {
                            self.ivars().content.as_ref()
                        }
                    }
                    None => self.ivars().content.as_ref(),
                };
                UIAccessibilityPostNotification(
                    UIAccessibilityScreenChangedNotification,
                    Some(target),
                );
            }
        }
    }

    fn layout_panes(&self) {
        self.sync_swipe_direction();
        let bounds = self.bounds();
        self.ivars().content.setFrame(bounds);
        self.ivars().scrim.setFrame(bounds);

        let max_w = (bounds.size.width - MIN_SCRIM_WIDTH).max(1.0);
        let drawer_w = (self.ivars().drawer_width as CGFloat).min(max_w);
        let x = if self.is_rtl() {
            bounds.size.width - drawer_w
        } else {
            0.0
        };
        let drawer_frame = CGRect::new(
            CGPoint::new(x, 0.0),
            CGSize::new(drawer_w, bounds.size.height),
        );
        self.ivars().drawer_container.setFrame(drawer_frame);
        self.ivars().drawer.setFrame(CGRect::new(
            CGPoint::new(0.0, 0.0),
            CGSize::new(drawer_w, bounds.size.height),
        ));
    }
}

impl DrawerPlatform for super::platform::UIKit {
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
            |view: Retained<ReactiveDrawerView>| view.into_super(),
            |_, _| {},
            modifier,
            &super::VIEW_REGISTRY_KEY,
        )
        .setup_in_component(ctx);
    }
}
