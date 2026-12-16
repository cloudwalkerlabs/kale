//! Shared Core Graphics [`DrawContext`] implementation for AppKit and UIKit.

use crate::widgets::{
    Color, DrawContext, LineCap, LineJoin, Path, PathSegment, Point, Rect, StrokeStyle,
};
use objc2_core_foundation::{CFRetained, CGFloat, CGPoint, CGRect, CGSize};
use objc2_core_graphics::{CGColor, CGContext, CGLineCap, CGLineJoin, CGMutablePath, CGPath};

pub(crate) struct CgDrawContext<'a, F> {
    ctx: &'a CGContext,
    resolve_color: F,
    save_depth: usize,
}

impl<'a, F> CgDrawContext<'a, F>
where
    F: Fn(Color) -> CFRetained<CGColor>,
{
    pub(crate) fn new(ctx: &'a CGContext, resolve_color: F) -> Self {
        // Isolate the draw callback's state from the caller's CGContext.
        CGContext::save_g_state(Some(ctx));
        Self {
            ctx,
            resolve_color,
            save_depth: 0,
        }
    }

    fn cg_rect(rect: Rect) -> CGRect {
        CGRect::new(
            CGPoint::new(rect.x as CGFloat, rect.y as CGFloat),
            CGSize::new(rect.width as CGFloat, rect.height as CGFloat),
        )
    }

    fn apply_stroke(&self, color: Color, stroke: &StrokeStyle) {
        let cg_color = (self.resolve_color)(color);
        CGContext::set_stroke_color_with_color(Some(self.ctx), Some(&cg_color));
        CGContext::set_line_width(Some(self.ctx), stroke.width as CGFloat);
        CGContext::set_line_cap(
            Some(self.ctx),
            match stroke.cap {
                LineCap::Butt => CGLineCap::Butt,
                LineCap::Round => CGLineCap::Round,
                LineCap::Square => CGLineCap::Square,
            },
        );
        CGContext::set_line_join(
            Some(self.ctx),
            match stroke.join {
                LineJoin::Miter => CGLineJoin::Miter,
                LineJoin::Round => CGLineJoin::Round,
                LineJoin::Bevel => CGLineJoin::Bevel,
            },
        );
        CGContext::set_miter_limit(Some(self.ctx), stroke.miter_limit as CGFloat);
        let dash = stroke.normalized_dash();
        if dash.is_empty() {
            unsafe {
                CGContext::set_line_dash(Some(self.ctx), 0.0, std::ptr::null(), 0);
            }
        } else {
            let lengths: Vec<CGFloat> = dash.iter().map(|&v| v as CGFloat).collect();
            unsafe {
                CGContext::set_line_dash(
                    Some(self.ctx),
                    stroke.normalized_dash_offset() as CGFloat,
                    lengths.as_ptr(),
                    lengths.len(),
                );
            }
        }
    }

    fn build_cg_path(path: &Path) -> CFRetained<CGMutablePath> {
        let cg_path = CGMutablePath::new();
        for segment in path.normalized_segments() {
            match segment {
                PathSegment::MoveTo(p) => unsafe {
                    CGMutablePath::move_to_point(
                        Some(&cg_path),
                        std::ptr::null(),
                        p.x as CGFloat,
                        p.y as CGFloat,
                    );
                },
                PathSegment::LineTo(p) => unsafe {
                    CGMutablePath::add_line_to_point(
                        Some(&cg_path),
                        std::ptr::null(),
                        p.x as CGFloat,
                        p.y as CGFloat,
                    );
                },
                PathSegment::QuadTo { control, to } => unsafe {
                    CGMutablePath::add_quad_curve_to_point(
                        Some(&cg_path),
                        std::ptr::null(),
                        control.x as CGFloat,
                        control.y as CGFloat,
                        to.x as CGFloat,
                        to.y as CGFloat,
                    );
                },
                PathSegment::CubicTo { c1, c2, to } => unsafe {
                    CGMutablePath::add_curve_to_point(
                        Some(&cg_path),
                        std::ptr::null(),
                        c1.x as CGFloat,
                        c1.y as CGFloat,
                        c2.x as CGFloat,
                        c2.y as CGFloat,
                        to.x as CGFloat,
                        to.y as CGFloat,
                    );
                },
                PathSegment::Close => {
                    CGMutablePath::close_subpath(Some(&cg_path));
                }
            }
        }
        cg_path
    }

    fn build_rounded_rect_path(rect: Rect, radius: f32) -> CFRetained<CGPath> {
        let clamped = radius.max(0.0).min(rect.width * 0.5).min(rect.height * 0.5) as CGFloat;
        unsafe {
            CGPath::with_rounded_rect(Self::cg_rect(rect), clamped, clamped, std::ptr::null())
        }
    }
}

impl<F> Drop for CgDrawContext<'_, F> {
    fn drop(&mut self) {
        while self.save_depth > 0 {
            self.save_depth -= 1;
            CGContext::restore_g_state(Some(self.ctx));
        }
        // Restore the outer isolation save taken in `new`.
        CGContext::restore_g_state(Some(self.ctx));
    }
}

impl<F> DrawContext for CgDrawContext<'_, F>
where
    F: Fn(Color) -> CFRetained<CGColor>,
{
    fn save(&mut self) {
        self.save_depth += 1;
        CGContext::save_g_state(Some(self.ctx));
    }

    fn restore(&mut self) {
        if self.save_depth == 0 {
            return;
        }
        self.save_depth -= 1;
        CGContext::restore_g_state(Some(self.ctx));
    }

    fn translate(&mut self, dx: f32, dy: f32) {
        CGContext::translate_ctm(Some(self.ctx), dx as CGFloat, dy as CGFloat);
    }

    fn scale(&mut self, sx: f32, sy: f32) {
        CGContext::scale_ctm(Some(self.ctx), sx as CGFloat, sy as CGFloat);
    }

    fn rotate(&mut self, radians: f32) {
        CGContext::rotate_ctm(Some(self.ctx), radians as CGFloat);
    }

    fn clip_rect(&mut self, rect: Rect) {
        CGContext::clip_to_rect(Some(self.ctx), Self::cg_rect(rect));
    }

    fn clip_path(&mut self, path: &Path) {
        let cg_path = Self::build_cg_path(path);
        CGContext::begin_path(Some(self.ctx));
        CGContext::add_path(Some(self.ctx), Some(&cg_path));
        CGContext::clip(Some(self.ctx));
    }

    fn draw_line(&mut self, from: Point, to: Point, color: Color, stroke: &StrokeStyle) {
        CGContext::save_g_state(Some(self.ctx));
        self.apply_stroke(color, stroke);
        CGContext::begin_path(Some(self.ctx));
        CGContext::move_to_point(Some(self.ctx), from.x as CGFloat, from.y as CGFloat);
        CGContext::add_line_to_point(Some(self.ctx), to.x as CGFloat, to.y as CGFloat);
        CGContext::stroke_path(Some(self.ctx));
        CGContext::restore_g_state(Some(self.ctx));
    }

    fn fill_rect(&mut self, rect: Rect, color: Color) {
        let cg_color = (self.resolve_color)(color);
        CGContext::set_fill_color_with_color(Some(self.ctx), Some(&cg_color));
        CGContext::fill_rect(Some(self.ctx), Self::cg_rect(rect));
    }

    fn stroke_rect(&mut self, rect: Rect, color: Color, stroke: &StrokeStyle) {
        CGContext::save_g_state(Some(self.ctx));
        self.apply_stroke(color, stroke);
        CGContext::stroke_rect(Some(self.ctx), Self::cg_rect(rect));
        CGContext::restore_g_state(Some(self.ctx));
    }

    fn fill_rounded_rect(&mut self, rect: Rect, radius: f32, color: Color) {
        let cg_color = (self.resolve_color)(color);
        let cg_path = Self::build_rounded_rect_path(rect, radius);
        CGContext::set_fill_color_with_color(Some(self.ctx), Some(&cg_color));
        CGContext::begin_path(Some(self.ctx));
        CGContext::add_path(Some(self.ctx), Some(&cg_path));
        CGContext::fill_path(Some(self.ctx));
    }

    fn stroke_rounded_rect(&mut self, rect: Rect, radius: f32, color: Color, stroke: &StrokeStyle) {
        CGContext::save_g_state(Some(self.ctx));
        self.apply_stroke(color, stroke);
        let cg_path = Self::build_rounded_rect_path(rect, radius);
        CGContext::begin_path(Some(self.ctx));
        CGContext::add_path(Some(self.ctx), Some(&cg_path));
        CGContext::stroke_path(Some(self.ctx));
        CGContext::restore_g_state(Some(self.ctx));
    }

    fn fill_oval(&mut self, rect: Rect, color: Color) {
        let cg_color = (self.resolve_color)(color);
        CGContext::set_fill_color_with_color(Some(self.ctx), Some(&cg_color));
        CGContext::fill_ellipse_in_rect(Some(self.ctx), Self::cg_rect(rect));
    }

    fn stroke_oval(&mut self, rect: Rect, color: Color, stroke: &StrokeStyle) {
        CGContext::save_g_state(Some(self.ctx));
        self.apply_stroke(color, stroke);
        CGContext::stroke_ellipse_in_rect(Some(self.ctx), Self::cg_rect(rect));
        CGContext::restore_g_state(Some(self.ctx));
    }

    fn fill_path(&mut self, path: &Path, color: Color) {
        let cg_color = (self.resolve_color)(color);
        let cg_path = Self::build_cg_path(path);
        CGContext::set_fill_color_with_color(Some(self.ctx), Some(&cg_color));
        CGContext::begin_path(Some(self.ctx));
        CGContext::add_path(Some(self.ctx), Some(&cg_path));
        CGContext::fill_path(Some(self.ctx));
    }

    fn stroke_path(&mut self, path: &Path, color: Color, stroke: &StrokeStyle) {
        CGContext::save_g_state(Some(self.ctx));
        self.apply_stroke(color, stroke);
        let cg_path = Self::build_cg_path(path);
        CGContext::begin_path(Some(self.ctx));
        CGContext::add_path(Some(self.ctx), Some(&cg_path));
        CGContext::stroke_path(Some(self.ctx));
        CGContext::restore_g_state(Some(self.ctx));
    }
}
