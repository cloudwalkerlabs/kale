use crate::Prop;
use crate::apple_view_props;
use crate::widgets::{Color, NativeView};
use block2::RcBlock;
use kale_core::{Signal, SignalExt};
use objc2::rc::{Retained, Weak};
use objc2::{DefinedClass, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::*;
use objc2_core_foundation::{CGFloat, CGPoint, CGRect, CGSize};
use objc2_core_graphics::{CGContext, CGLineCap, CGPath};
use objc2_foundation::*;
use std::cell::{Cell, RefCell};
use std::f64::consts::TAU;
use std::ptr::NonNull;

pub type ProgressIndicator = NativeView<Retained<NSView>, Retained<NSProgressIndicator>>;

#[derive(Default)]
struct ProgressState {
    is_bar: Cell<bool>,
    color: Cell<Option<Color>>,
    spinner_phase: Cell<u8>,
    spinner_timer: RefCell<Option<Retained<NSTimer>>>,
}

define_class!(
    #[unsafe(super(NSProgressIndicator))]
    #[thread_kind = MainThreadOnly]
    #[name = "KaleProgressIndicator"]
    #[ivars = ProgressState]
    struct KaleProgressIndicator;

    impl KaleProgressIndicator {
        #[unsafe(method(wantsUpdateLayer))]
        fn wants_update_layer(&self) -> bool {
            if self.ivars().color.get().is_some() {
                false
            } else {
                unsafe { msg_send![super(self), wantsUpdateLayer] }
            }
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, dirty_rect: NSRect) {
            let Some(color) = self.ivars().color.get() else {
                unsafe { let _: () = msg_send![super(self), drawRect: dirty_rect]; }
                return;
            };
            let Some(ns_ctx) = NSGraphicsContext::currentContext() else {
                return;
            };
            let cg = ns_ctx.CGContext();
            if self.ivars().is_bar.get() {
                self.draw_colored_bar(&cg, color);
            } else {
                self.draw_colored_spinner(&cg, color);
            }
        }

        #[unsafe(method(layout))]
        fn layout(&self) {
            unsafe { let _: () = msg_send![super(self), layout]; }
            self.sync_native_subviews();
        }

        #[unsafe(method(setDoubleValue:))]
        fn set_double_value(&self, value: f64) {
            unsafe { let _: () = msg_send![super(self), setDoubleValue: value]; }
            if self.ivars().color.get().is_some() {
                self.setNeedsDisplay(true);
            }
        }

        #[unsafe(method(setMinValue:))]
        fn set_min_value(&self, value: f64) {
            unsafe { let _: () = msg_send![super(self), setMinValue: value]; }
            if self.ivars().color.get().is_some() {
                self.setNeedsDisplay(true);
            }
        }

        #[unsafe(method(setMaxValue:))]
        fn set_max_value(&self, value: f64) {
            unsafe { let _: () = msg_send![super(self), setMaxValue: value]; }
            if self.ivars().color.get().is_some() {
                self.setNeedsDisplay(true);
            }
        }

        #[unsafe(method(viewDidChangeEffectiveAppearance))]
        fn appearance_changed(&self) {
            unsafe { let _: () = msg_send![super(self), viewDidChangeEffectiveAppearance]; }
            if self.ivars().color.get().is_some() {
                self.setNeedsDisplay(true);
            }
        }

        #[unsafe(method(viewWillMoveToWindow:))]
        fn will_move_to_window(&self, new_window: Option<&NSWindow>) {
            unsafe { let _: () = msg_send![super(self), viewWillMoveToWindow: new_window]; }
            if new_window.is_none() {
                self.stop_spinner_timer();
            } else if !self.ivars().is_bar.get() && self.ivars().color.get().is_some() {
                self.ensure_spinner_timer();
            }
        }
    }
);

impl KaleProgressIndicator {
    fn new(mtm: MainThreadMarker, is_bar: bool) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(ProgressState {
            is_bar: Cell::new(is_bar),
            ..ProgressState::default()
        });
        unsafe { msg_send![super(this), init] }
    }

    fn set_color(&self, color: Color) {
        self.ivars().color.set(Some(color));
        self.sync_native_subviews();
        if !self.ivars().is_bar.get() {
            unsafe { self.stopAnimation(None) };
            self.ensure_spinner_timer();
        }
        self.setNeedsDisplay(true);
    }

    fn sync_native_subviews(&self) {
        let hide = self.ivars().color.get().is_some();
        for subview in self.subviews().iter() {
            subview.setHidden(hide);
        }
    }

    fn ensure_spinner_timer(&self) {
        if self.ivars().spinner_timer.borrow().is_some() {
            return;
        }
        let weak = Weak::from(self);
        let block = RcBlock::new(move |timer: NonNull<NSTimer>| {
            let Some(view) = weak.load() else {
                unsafe { timer.as_ref().invalidate() };
                return;
            };
            let next = (view.ivars().spinner_phase.get() + 1) % 8;
            view.ivars().spinner_phase.set(next);
            view.setNeedsDisplay(true);
        });
        let timer =
            unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(0.085, true, &block) };
        *self.ivars().spinner_timer.borrow_mut() = Some(timer);
    }

    fn stop_spinner_timer(&self) {
        if let Some(timer) = self.ivars().spinner_timer.borrow_mut().take() {
            timer.invalidate();
        }
    }

    fn draw_colored_bar(&self, cg: &CGContext, color: Color) {
        let bounds = self.bounds();
        let track_w = bounds.size.width.max(0.0);
        let bar_h = bounds.size.height.min(6.0).max(4.0);
        if track_w <= 0.0 {
            return;
        }
        let radius = (bar_h * 0.5).min(track_w * 0.5);
        let track_y = bounds.origin.y + (bounds.size.height - bar_h) * 0.5;
        let track_rect = CGRect::new(
            CGPoint::new(bounds.origin.x as CGFloat, track_y as CGFloat),
            CGSize::new(track_w as CGFloat, bar_h as CGFloat),
        );
        let track_path = unsafe {
            CGPath::with_rounded_rect(
                track_rect,
                radius as CGFloat,
                radius as CGFloat,
                std::ptr::null(),
            )
        };

        CGContext::save_g_state(Some(cg));
        let track_color = NSColor::colorWithSRGBRed_green_blue_alpha(0.5, 0.5, 0.5, 0.22).CGColor();
        CGContext::set_fill_color_with_color(Some(cg), Some(&track_color));
        CGContext::add_path(Some(cg), Some(&track_path));
        CGContext::fill_path(Some(cg));

        let min = self.minValue();
        let max = self.maxValue();
        let fraction = if max > min {
            ((self.doubleValue() - min) / (max - min)).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let fill_w = track_w * fraction;
        if fill_w > 0.0 {
            CGContext::add_path(Some(cg), Some(&track_path));
            CGContext::clip(Some(cg));
            let rtl =
                self.userInterfaceLayoutDirection() == NSUserInterfaceLayoutDirection::RightToLeft;
            let fill_x = if rtl {
                bounds.origin.x + track_w - fill_w
            } else {
                bounds.origin.x
            };
            let fill_radius = (bar_h * 0.5).min(fill_w * 0.5);
            let fill_rect = CGRect::new(
                CGPoint::new(fill_x as CGFloat, track_y as CGFloat),
                CGSize::new(fill_w as CGFloat, bar_h as CGFloat),
            );
            let fill_path = unsafe {
                CGPath::with_rounded_rect(
                    fill_rect,
                    fill_radius as CGFloat,
                    fill_radius as CGFloat,
                    std::ptr::null(),
                )
            };
            let fill_color = super::label::native_color(color).CGColor();
            CGContext::set_fill_color_with_color(Some(cg), Some(&fill_color));
            CGContext::add_path(Some(cg), Some(&fill_path));
            CGContext::fill_path(Some(cg));
        }
        CGContext::restore_g_state(Some(cg));
    }

    fn draw_colored_spinner(&self, cg: &CGContext, color: Color) {
        const SPOKES: usize = 8;
        let bounds = self.bounds();
        let size = bounds.size.width.min(bounds.size.height);
        if size <= 1.0 {
            return;
        }
        let cx = bounds.origin.x + bounds.size.width * 0.5;
        let cy = bounds.origin.y + bounds.size.height * 0.5;
        let inner_r = size * 0.21;
        let outer_r = size * 0.43;
        let stroke_w = (size * 0.115).max(1.5);
        let phase = usize::from(self.ivars().spinner_phase.get());
        let base_color = super::label::native_color(color);

        CGContext::save_g_state(Some(cg));
        CGContext::set_line_cap(Some(cg), CGLineCap::Round);
        CGContext::set_line_width(Some(cg), stroke_w as CGFloat);
        for i in 0..SPOKES {
            // Clockwise progression matching macOS spinning indicator.
            let step = (SPOKES + phase - i) % SPOKES;
            let alpha = 0.20 + 0.80 * (1.0 - step as f64 / SPOKES as f64);
            let angle = (i as f64 / SPOKES as f64) * TAU;
            let cos = angle.cos();
            let sin = -angle.sin();
            let spoke_color = base_color
                .colorWithAlphaComponent(alpha as CGFloat)
                .CGColor();
            CGContext::set_stroke_color_with_color(Some(cg), Some(&spoke_color));
            CGContext::begin_path(Some(cg));
            CGContext::move_to_point(
                Some(cg),
                (cx + inner_r * cos) as CGFloat,
                (cy + inner_r * sin) as CGFloat,
            );
            CGContext::add_line_to_point(
                Some(cg),
                (cx + outer_r * cos) as CGFloat,
                (cy + outer_r * sin) as CGFloat,
            );
            CGContext::stroke_path(Some(cg));
        }
        CGContext::restore_g_state(Some(cg));
    }
}

apple_view_props! {
    ProgressIndicator on NSProgressIndicator {
        pub double_value: f64;
        pub min_value: f64;
        pub max_value: f64;
    }
}

pub static PROP_INDETERMINATE: Prop<ProgressIndicator, Retained<NSProgressIndicator>, bool> =
    Prop::new(|pi, indeterminate| {
        pi.setIndeterminate(indeterminate);
        if indeterminate {
            unsafe { pi.startAnimation(None) };
        } else {
            unsafe { pi.stopAnimation(None) };
        }
    });

static PROP_COLOR: Prop<ProgressIndicator, Retained<NSProgressIndicator>, Color> =
    Prop::new(|pi, color| {
        if let Some(indicator) = pi.downcast_ref::<KaleProgressIndicator>() {
            indicator.set_color(color);
        }
    });

impl ProgressIndicator {
    /// A determinate bar; `value` is in percent, 0–100, as on the other
    /// backends.
    fn build_bar(value: impl Signal<Value = f64> + 'static) -> Self {
        NativeView::from_parts(
            |_| {
                let mtm = MainThreadMarker::new().expect("must be on main thread");
                let pi: Retained<NSProgressIndicator> =
                    KaleProgressIndicator::new(mtm, true).into_super();
                pi.setStyle(NSProgressIndicatorStyle::Bar);
                pi.setIndeterminate(false);
                pi.setMinValue(0.0);
                pi.setMaxValue(100.0);
                pi
            },
            |view| view.into_super(),
            move |_, _| {},
            Default::default(),
            &super::VIEW_REGISTRY_KEY,
        )
        .bind(PROP_DOUBLE_VALUE, value.map_value(|v| v.clamp(0.0, 100.0)))
    }

    fn build_spinner() -> Self {
        NativeView::from_parts(
            |_| {
                let mtm = MainThreadMarker::new().expect("must be on main thread");
                let pi: Retained<NSProgressIndicator> =
                    KaleProgressIndicator::new(mtm, false).into_super();
                pi.setStyle(NSProgressIndicatorStyle::Spinning);
                pi.setIndeterminate(true);
                unsafe { pi.startAnimation(None) };
                pi
            },
            |view| view.into_super(),
            move |_, _| {},
            Default::default(),
            &super::VIEW_REGISTRY_KEY,
        )
    }
}

impl crate::widgets::ProgressIndicator for ProgressIndicator {
    fn new_bar(value: impl Signal<Value = usize> + 'static) -> Self {
        Self::build_bar(value.map_value(|v| v as f64))
    }

    fn new_spinner() -> Self {
        Self::build_spinner()
    }

    fn color(self, color: impl Signal<Value = Color> + 'static) -> Self {
        self.bind_keyed("color", move |view, ctx| {
            PROP_COLOR.bind(ctx, view, color);
        })
    }
}
