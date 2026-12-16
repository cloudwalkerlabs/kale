//! GTK 4 [`Canvas`](crate::widgets::Canvas) backed by `gtk4::DrawingArea`
//! drawing into Cairo (`gtk4::cairo::Context`).

use crate::widgets::{
    self, COLOR_SCHEME, CanvasSize, Color, ColorScheme, DrawContext, LineCap, LineJoin, Modifier,
    NativeView, Path, PathSegment, Point, Rect, StrokeStyle, WithModifier,
};
use gtk4::cairo;
use gtk4::gdk;
use gtk4::prelude::*;
use reactive_core::{Component, SetupContext, Signal};
use std::f64::consts::{FRAC_PI_2, PI, TAU};
use std::rc::Rc;

struct CairoDrawContext<'a> {
    area: Option<&'a gtk4::DrawingArea>,
    cr: &'a cairo::Context,
    scheme: ColorScheme,
    is_singular: bool,
    singular_stack: Vec<bool>,
}

impl<'a> CairoDrawContext<'a> {
    fn new(area: &'a gtk4::DrawingArea, cr: &'a cairo::Context, scheme: ColorScheme) -> Self {
        Self {
            area: Some(area),
            cr,
            scheme,
            is_singular: false,
            singular_stack: Vec::new(),
        }
    }

    #[allow(deprecated)]
    fn resolve_rgba(&self, color: Color) -> gdk::RGBA {
        match color {
            Color::Rgba { r, g, b, a } => gdk::RGBA::new(r, g, b, a),
            Color::Label => match self.scheme {
                ColorScheme::Dark => gdk::RGBA::new(0.95, 0.96, 0.98, 1.0),
                ColorScheme::Light => gdk::RGBA::new(0.12, 0.14, 0.18, 1.0),
            },
            Color::SecondaryLabel => match self.scheme {
                ColorScheme::Dark => gdk::RGBA::new(0.68, 0.72, 0.78, 1.0),
                ColorScheme::Light => gdk::RGBA::new(0.40, 0.44, 0.50, 1.0),
            },
            Color::Background => match self.scheme {
                ColorScheme::Dark => gdk::RGBA::new(0.11, 0.11, 0.12, 1.0),
                ColorScheme::Light => gdk::RGBA::new(0.98, 0.98, 0.98, 1.0),
            },
            Color::SecondaryBackground => match self.scheme {
                ColorScheme::Dark => gdk::RGBA::new(0.17, 0.17, 0.18, 1.0),
                ColorScheme::Light => gdk::RGBA::new(0.93, 0.93, 0.94, 1.0),
            },
            Color::Accent | Color::Selection => self
                .area
                .and_then(|area| area.style_context().lookup_color("theme_selected_bg_color"))
                .unwrap_or_else(|| gdk::RGBA::new(0.21, 0.52, 0.89, 1.0)),
            Color::OnAccent | Color::OnSelection => self
                .area
                .and_then(|area| area.style_context().lookup_color("theme_selected_fg_color"))
                .unwrap_or(gdk::RGBA::WHITE),
            Color::InverseSurface => {
                let mut fg = self
                    .area
                    .and_then(|area| area.style_context().lookup_color("theme_fg_color"))
                    .unwrap_or_else(|| self.resolve_rgba(Color::Label));
                fg.set_alpha(1.0);
                fg
            }
            Color::Destructive => gdk::RGBA::new(0.88, 0.11, 0.14, 1.0),
            Color::Separator => match self.scheme {
                ColorScheme::Dark => gdk::RGBA::new(1.0, 1.0, 1.0, 0.15),
                ColorScheme::Light => gdk::RGBA::new(0.0, 0.0, 0.0, 0.15),
            },
        }
    }

    fn set_color(&self, color: Color) {
        let rgba = self.resolve_rgba(color);
        self.cr.set_source_rgba(
            rgba.red() as f64,
            rgba.green() as f64,
            rgba.blue() as f64,
            rgba.alpha() as f64,
        );
    }

    fn apply_stroke(&self, color: Color, stroke: &StrokeStyle) {
        self.set_color(color);
        self.cr.set_line_width(stroke.width as f64);
        self.cr.set_line_cap(match stroke.cap {
            LineCap::Butt => cairo::LineCap::Butt,
            LineCap::Round => cairo::LineCap::Round,
            LineCap::Square => cairo::LineCap::Square,
        });
        self.cr.set_line_join(match stroke.join {
            LineJoin::Miter => cairo::LineJoin::Miter,
            LineJoin::Round => cairo::LineJoin::Round,
            LineJoin::Bevel => cairo::LineJoin::Bevel,
        });
        self.cr.set_miter_limit(stroke.miter_limit as f64);
        let dash = stroke.normalized_dash();
        if dash.is_empty() {
            self.cr.set_dash(&[], 0.0);
        } else {
            let dashes: Vec<f64> = dash.iter().map(|&v| v as f64).collect();
            self.cr
                .set_dash(&dashes, stroke.normalized_dash_offset() as f64);
        }
    }

    fn finish(&mut self) {
        while !self.singular_stack.is_empty() {
            self.restore();
        }
    }

    fn append_path(&self, path: &Path) {
        self.cr.new_path();
        let mut current = Point::ZERO;
        let mut subpath_start = Point::ZERO;
        for segment in path.normalized_segments() {
            match segment {
                PathSegment::MoveTo(p) => {
                    self.cr.move_to(p.x as f64, p.y as f64);
                    current = p;
                    subpath_start = p;
                }
                PathSegment::LineTo(p) => {
                    self.cr.line_to(p.x as f64, p.y as f64);
                    current = p;
                }
                PathSegment::QuadTo { control, to } => {
                    // Exact quadratic-to-cubic Bézier elevation.
                    let c1x = current.x + (2.0 / 3.0) * (control.x - current.x);
                    let c1y = current.y + (2.0 / 3.0) * (control.y - current.y);
                    let c2x = to.x + (2.0 / 3.0) * (control.x - to.x);
                    let c2y = to.y + (2.0 / 3.0) * (control.y - to.y);
                    self.cr.curve_to(
                        c1x as f64,
                        c1y as f64,
                        c2x as f64,
                        c2y as f64,
                        to.x as f64,
                        to.y as f64,
                    );
                    current = to;
                }
                PathSegment::CubicTo { c1, c2, to } => {
                    self.cr.curve_to(
                        c1.x as f64,
                        c1.y as f64,
                        c2.x as f64,
                        c2.y as f64,
                        to.x as f64,
                        to.y as f64,
                    );
                    current = to;
                }
                PathSegment::Close => {
                    self.cr.close_path();
                    current = subpath_start;
                }
            }
        }
    }

    fn append_rounded_rect(&self, rect: Rect, radius: f32) {
        let r = radius.max(0.0).min(rect.width * 0.5).min(rect.height * 0.5) as f64;
        let x = rect.x as f64;
        let y = rect.y as f64;
        let w = rect.width as f64;
        let h = rect.height as f64;
        self.cr.new_sub_path();
        if r <= 0.0 {
            self.cr.rectangle(x, y, w, h);
        } else {
            self.cr.arc(x + w - r, y + r, r, -FRAC_PI_2, 0.0);
            self.cr.arc(x + w - r, y + h - r, r, 0.0, FRAC_PI_2);
            self.cr.arc(x + r, y + h - r, r, FRAC_PI_2, PI);
            self.cr.arc(x + r, y + r, r, PI, 3.0 * FRAC_PI_2);
            self.cr.close_path();
        }
    }
}

impl DrawContext for CairoDrawContext<'_> {
    fn save(&mut self) {
        self.singular_stack.push(self.is_singular);
        let _ = self.cr.save();
    }

    fn restore(&mut self) {
        let Some(was_singular) = self.singular_stack.pop() else {
            return;
        };
        self.is_singular = was_singular;
        let _ = self.cr.restore();
    }

    fn translate(&mut self, dx: f32, dy: f32) {
        if self.is_singular {
            return;
        }
        if !dx.is_finite() || !dy.is_finite() {
            self.is_singular = true;
            return;
        }
        self.cr.translate(dx as f64, dy as f64);
    }

    fn scale(&mut self, sx: f32, sy: f32) {
        if self.is_singular {
            return;
        }
        if sx == 0.0 || sy == 0.0 || !sx.is_finite() || !sy.is_finite() {
            self.is_singular = true;
            return;
        }
        let mut next = self.cr.matrix();
        next.scale(sx as f64, sy as f64);
        if next.try_invert().is_err() {
            self.is_singular = true;
            return;
        }
        self.cr.scale(sx as f64, sy as f64);
    }

    fn rotate(&mut self, radians: f32) {
        if self.is_singular {
            return;
        }
        if !radians.is_finite() {
            self.is_singular = true;
            return;
        }
        self.cr.rotate(radians as f64);
    }

    fn clip_rect(&mut self, rect: Rect) {
        if self.is_singular {
            return;
        }
        self.cr.new_path();
        self.cr.rectangle(
            rect.x as f64,
            rect.y as f64,
            rect.width as f64,
            rect.height as f64,
        );
        self.cr.clip();
    }

    fn clip_path(&mut self, path: &Path) {
        if self.is_singular {
            return;
        }
        self.append_path(path);
        self.cr.clip();
    }

    fn draw_line(&mut self, from: Point, to: Point, color: Color, stroke: &StrokeStyle) {
        if self.is_singular {
            return;
        }
        let _ = self.cr.save();
        self.apply_stroke(color, stroke);
        self.cr.new_path();
        self.cr.move_to(from.x as f64, from.y as f64);
        self.cr.line_to(to.x as f64, to.y as f64);
        let _ = self.cr.stroke();
        let _ = self.cr.restore();
    }

    fn fill_rect(&mut self, rect: Rect, color: Color) {
        if self.is_singular {
            return;
        }
        self.set_color(color);
        self.cr.new_path();
        self.cr.rectangle(
            rect.x as f64,
            rect.y as f64,
            rect.width as f64,
            rect.height as f64,
        );
        let _ = self.cr.fill();
    }

    fn stroke_rect(&mut self, rect: Rect, color: Color, stroke: &StrokeStyle) {
        if self.is_singular {
            return;
        }
        let _ = self.cr.save();
        self.apply_stroke(color, stroke);
        self.cr.new_path();
        self.cr.rectangle(
            rect.x as f64,
            rect.y as f64,
            rect.width as f64,
            rect.height as f64,
        );
        let _ = self.cr.stroke();
        let _ = self.cr.restore();
    }

    fn fill_rounded_rect(&mut self, rect: Rect, radius: f32, color: Color) {
        if self.is_singular {
            return;
        }
        self.set_color(color);
        self.cr.new_path();
        self.append_rounded_rect(rect, radius);
        let _ = self.cr.fill();
    }

    fn stroke_rounded_rect(&mut self, rect: Rect, radius: f32, color: Color, stroke: &StrokeStyle) {
        if self.is_singular {
            return;
        }
        let _ = self.cr.save();
        self.apply_stroke(color, stroke);
        self.cr.new_path();
        self.append_rounded_rect(rect, radius);
        let _ = self.cr.stroke();
        let _ = self.cr.restore();
    }

    fn fill_oval(&mut self, rect: Rect, color: Color) {
        if self.is_singular || rect.width <= 0.0 || rect.height <= 0.0 {
            return;
        }
        let _ = self.cr.save();
        self.set_color(color);
        self.cr.translate(
            (rect.x + rect.width * 0.5) as f64,
            (rect.y + rect.height * 0.5) as f64,
        );
        self.cr
            .scale((rect.width * 0.5) as f64, (rect.height * 0.5) as f64);
        self.cr.new_path();
        self.cr.arc(0.0, 0.0, 1.0, 0.0, TAU);
        let _ = self.cr.fill();
        let _ = self.cr.restore();
    }

    fn stroke_oval(&mut self, rect: Rect, color: Color, stroke: &StrokeStyle) {
        if self.is_singular || rect.width <= 0.0 || rect.height <= 0.0 {
            return;
        }
        let _ = self.cr.save();
        self.apply_stroke(color, stroke);
        self.cr.save().ok();
        self.cr.translate(
            (rect.x + rect.width * 0.5) as f64,
            (rect.y + rect.height * 0.5) as f64,
        );
        self.cr
            .scale((rect.width * 0.5) as f64, (rect.height * 0.5) as f64);
        self.cr.new_path();
        self.cr.arc(0.0, 0.0, 1.0, 0.0, TAU);
        // Restore transform before stroking so stroke width is uniform in logical px.
        let _ = self.cr.restore();
        let _ = self.cr.stroke();
        let _ = self.cr.restore();
    }

    fn fill_path(&mut self, path: &Path, color: Color) {
        if self.is_singular {
            return;
        }
        self.set_color(color);
        self.append_path(path);
        let _ = self.cr.fill();
    }

    fn stroke_path(&mut self, path: &Path, color: Color, stroke: &StrokeStyle) {
        if self.is_singular {
            return;
        }
        let _ = self.cr.save();
        self.apply_stroke(color, stroke);
        self.append_path(path);
        let _ = self.cr.stroke();
        let _ = self.cr.restore();
    }
}

pub struct Canvas(NativeView<gtk4::Widget, gtk4::DrawingArea>);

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
        let draw: Rc<dyn Fn(&mut dyn DrawContext, CanvasSize)> = Rc::new(draw);
        Self(
            NativeView::from_parts(
                |_| gtk4::DrawingArea::new(),
                |area| area.upcast(),
                |_, _| {},
                Modifier::default(),
                &super::VIEW_REGISTRY_KEY,
            )
            .bind_setup(move |area, ctx| {
                let weak = area.downgrade();
                let tracker = Rc::new(ctx.create_fn_tracking(move || {
                    if let Some(area) = weak.upgrade() {
                        area.queue_draw();
                    }
                }));
                let color_scheme = ctx.use_context(&COLOR_SCHEME);
                let draw = draw.clone();
                area.set_draw_func(move |area, cr, width, height| {
                    let size = CanvasSize::new(width as f32, height as f32);
                    tracker.run_tracking(|| {
                        let scheme = color_scheme
                            .as_ref()
                            .map(Signal::read)
                            .unwrap_or(ColorScheme::Light);
                        let _ = cr.save();
                        let mut dc = CairoDrawContext::new(area, cr, scheme);
                        draw(&mut dc, size);
                        dc.finish();
                        let _ = cr.restore();
                    });
                });
                let area_cleanup = area.clone();
                ctx.on_cleanup(move || {
                    area_cleanup.unset_draw_func();
                });
            }),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_scale_inside_save_restore_does_not_poison_subsequent_draws() {
        let mut surface = cairo::ImageSurface::create(cairo::Format::ARgb32, 16, 16).unwrap();
        {
            let cr = cairo::Context::new(&surface).unwrap();
            let mut dc = CairoDrawContext {
                area: None,
                cr: &cr,
                scheme: ColorScheme::Light,
                is_singular: false,
                singular_stack: Vec::new(),
            };
            dc.save();
            dc.scale(0.0, 1.0);
            dc.fill_rect(
                Rect::new(0.0, 0.0, 16.0, 16.0),
                Color::rgba(1.0, 0.0, 0.0, 1.0),
            );
            dc.restore();

            // Subsequent draw after restore must succeed and paint pixels.
            dc.fill_rect(
                Rect::new(4.0, 4.0, 8.0, 8.0),
                Color::rgba(0.0, 1.0, 0.0, 1.0),
            );
            assert_eq!(cr.status(), Ok(()));
        }

        surface.flush();
        let data = surface.data().unwrap();
        // Pixel (0, 0) was only touched under scale(0, 1) -> must remain transparent.
        assert_eq!(&data[0..4], &[0, 0, 0, 0]);
        // Pixel (6, 6) was painted opaque green after restore (BGRA premultiplied).
        let idx = (6 * 16 + 6) * 4;
        assert_eq!(data[idx + 3], 255);
        assert_eq!(data[idx + 1], 255);
        assert_eq!(data[idx + 2], 0);
    }

    #[test]
    fn extra_restore_and_unbalanced_save_preserve_cairo_state() {
        let mut surface = cairo::ImageSurface::create(cairo::Format::ARgb32, 16, 16).unwrap();
        {
            let cr = cairo::Context::new(&surface).unwrap();
            let _ = cr.save();
            let mut dc = CairoDrawContext {
                area: None,
                cr: &cr,
                scheme: ColorScheme::Light,
                is_singular: false,
                singular_stack: Vec::new(),
            };
            // Extra restore with empty stack must be a no-op (no CAIRO_STATUS_INVALID_RESTORE).
            dc.restore();
            dc.save();
            dc.translate(4.0, 4.0);
            dc.fill_rect(
                Rect::new(0.0, 0.0, 4.0, 4.0),
                Color::rgba(0.0, 0.0, 1.0, 1.0),
            );
            // Unmatched save is unwound by finish().
            dc.finish();
            assert_eq!(cr.status(), Ok(()));
            // Outer caller save is still intact and restorable.
            let _ = cr.restore();
            assert_eq!(cr.status(), Ok(()));
        }

        surface.flush();
        let data = surface.data().unwrap();
        let idx = (5 * 16 + 5) * 4;
        assert_eq!(data[idx + 3], 255);
        assert_eq!(data[idx], 255); // Blue in BGRA
    }

    #[test]
    fn invalid_dash_pattern_falls_back_to_solid_without_poisoning_cairo() {
        let mut surface = cairo::ImageSurface::create(cairo::Format::ARgb32, 16, 16).unwrap();
        {
            let cr = cairo::Context::new(&surface).unwrap();
            let mut dc = CairoDrawContext {
                area: None,
                cr: &cr,
                scheme: ColorScheme::Light,
                is_singular: false,
                singular_stack: Vec::new(),
            };
            let invalid = StrokeStyle {
                width: 2.0,
                dash: vec![0.0, 0.0],
                dash_offset: f32::NAN,
                ..StrokeStyle::default()
            };
            dc.draw_line(
                Point::new(0.0, 4.0),
                Point::new(16.0, 4.0),
                Color::rgba(1.0, 0.0, 0.0, 1.0),
                &invalid,
            );
            dc.fill_rect(
                Rect::new(2.0, 10.0, 6.0, 4.0),
                Color::rgba(0.0, 1.0, 0.0, 1.0),
            );
            assert_eq!(cr.status(), Ok(()));
        }

        surface.flush();
        let data = surface.data().unwrap();
        // Subsequent green rect must still render.
        let idx = (12 * 16 + 4) * 4;
        assert_eq!(data[idx + 3], 255);
        assert_eq!(data[idx + 1], 255);
    }

    #[test]
    fn closed_subpath_continuation_draws_extension_from_start() {
        let mut surface = cairo::ImageSurface::create(cairo::Format::ARgb32, 40, 20).unwrap();
        {
            let cr = cairo::Context::new(&surface).unwrap();
            let mut dc = CairoDrawContext {
                area: None,
                cr: &cr,
                scheme: ColorScheme::Light,
                is_singular: false,
                singular_stack: Vec::new(),
            };
            let mut path = Path::new();
            path.rect(Rect::new(5.0, 5.0, 10.0, 10.0))
                .line_to(Point::new(30.0, 5.0));
            dc.stroke_path(
                &path,
                Color::rgba(1.0, 0.0, 0.0, 1.0),
                &StrokeStyle::new(2.0),
            );
            assert_eq!(cr.status(), Ok(()));
        }

        surface.flush();
        let data = surface.data().unwrap();
        // Extension passes through (25, 5).
        let idx = (5 * 40 + 25) * 4;
        assert_eq!(data[idx + 3], 255);
        assert_eq!(data[idx + 2], 255); // Red in BGRA
    }
}
