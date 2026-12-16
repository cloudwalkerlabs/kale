//! AppKit [`Canvas`](crate::widgets::Canvas) backed by a flipped `NSView`
//! drawing into Core Graphics (`CGContext`).

use crate::apple::cg_canvas::CgDrawContext;
use crate::widgets::{self, CanvasSize, DrawContext, Modifier, NativeView, WithModifier};
use objc2::rc::{Retained, Weak};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSGraphicsContext, NSView};
use objc2_foundation::{NSObjectProtocol, NSRect};
use reactive_core::{Component, FunctionTracker, SetupContext};
use std::cell::RefCell;
use std::rc::Rc;

type DrawFn = Rc<dyn Fn(&mut dyn DrawContext, CanvasSize)>;

struct CanvasViewIvars {
    draw: DrawFn,
    tracker: RefCell<Option<FunctionTracker>>,
}

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "ReactiveCanvasView"]
    #[ivars = CanvasViewIvars]
    struct ReactiveCanvasView;

    unsafe impl NSObjectProtocol for ReactiveCanvasView {}

    impl ReactiveCanvasView {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty_rect: NSRect) {
            let Some(ns_ctx) = NSGraphicsContext::currentContext() else {
                return;
            };
            let cg_ctx = ns_ctx.CGContext();
            let bounds = self.bounds();
            let size = CanvasSize::new(bounds.size.width as f32, bounds.size.height as f32);
            let mut dc = CgDrawContext::new(&cg_ctx, |color| {
                super::label::native_color(color).CGColor().into()
            });
            let draw = &self.ivars().draw;
            match self.ivars().tracker.borrow().as_ref() {
                Some(tracker) => tracker.run_tracking(|| draw(&mut dc, size)),
                None => draw(&mut dc, size),
            }
        }
    }
);

impl ReactiveCanvasView {
    fn new(draw: DrawFn, mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(CanvasViewIvars {
            draw,
            tracker: RefCell::new(None),
        });
        let view: Retained<Self> = unsafe { msg_send![super(this), init] };
        view.setWantsLayer(true);
        view
    }
}

pub struct Canvas(NativeView<Retained<NSView>, Retained<ReactiveCanvasView>>);

impl WithModifier for Canvas {
    fn modifier(self, modifier: Modifier) -> Self {
        Self(self.0.modifier(modifier))
    }
}

impl Component for Canvas {
    fn setup(self: Box<Self>, ctx: &mut SetupContext) {
        self.0.setup_in_component(ctx);
    }
}

impl widgets::Canvas for Canvas {
    fn new(draw: impl Fn(&mut dyn DrawContext, CanvasSize) + 'static) -> Self {
        let draw: DrawFn = Rc::new(draw);
        Self(
            NativeView::from_parts(
                move |_| {
                    let mtm = MainThreadMarker::new().expect("must be on main thread");
                    ReactiveCanvasView::new(draw.clone(), mtm)
                },
                |view| view.into_super(),
                |_, _| {},
                Modifier::default(),
                &super::VIEW_REGISTRY_KEY,
            )
            .bind_setup(|view, ctx| {
                let weak = Weak::from_retained(&view);
                let tracker = ctx.create_fn_tracking(move || {
                    if let Some(view) = weak.load() {
                        view.setNeedsDisplay(true);
                    }
                });
                view.ivars().tracker.replace(Some(tracker));
            }),
        )
    }
}
