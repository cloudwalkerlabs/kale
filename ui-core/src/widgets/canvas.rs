//! Shared 2D immediate-mode drawing primitives and the [`Canvas`] widget trait.
//!
//! Coordinates are in logical pixels (`dp` / `pt`) with `(0.0, 0.0)` at the
//! canvas's top-left corner, `+x` right, and `+y` down across every backend.

use crate::widgets::{Color, WithModifier};
use reactive_core::Component;
use std::borrow::Cow;
use std::f32::consts::FRAC_PI_2;

/// A 2D point in logical pixels, with `(0.0, 0.0)` at the canvas's top-left corner.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

impl Point {
    pub const ZERO: Self = Self { x: 0.0, y: 0.0 };

    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
}

/// Logical dimensions of a [`Canvas`] during a draw pass.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CanvasSize {
    pub width: f32,
    pub height: f32,
}

impl CanvasSize {
    pub const ZERO: Self = Self {
        width: 0.0,
        height: 0.0,
    };

    pub const fn new(width: f32, height: f32) -> Self {
        Self { width, height }
    }
}

/// An axis-aligned rectangle in logical pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    pub const ZERO: Self = Self {
        x: 0.0,
        y: 0.0,
        width: 0.0,
        height: 0.0,
    };

    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub const fn from_size(size: CanvasSize) -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            width: size.width,
            height: size.height,
        }
    }

    pub fn right(&self) -> f32 {
        self.x + self.width
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.height
    }

    pub fn center(&self) -> Point {
        Point::new(self.x + self.width * 0.5, self.y + self.height * 0.5)
    }
}

/// Shape of the endpoints of a stroked line or open path.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum LineCap {
    #[default]
    Butt,
    Round,
    Square,
}

/// Shape of the corners where two stroked segments meet.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum LineJoin {
    #[default]
    Miter,
    Round,
    Bevel,
}

/// Stroke styling for lines, shapes, and paths.
#[derive(Clone, Debug, PartialEq)]
pub struct StrokeStyle {
    pub width: f32,
    pub cap: LineCap,
    pub join: LineJoin,
    pub miter_limit: f32,
    pub dash: Vec<f32>,
    pub dash_offset: f32,
}

impl Default for StrokeStyle {
    fn default() -> Self {
        Self {
            width: 1.0,
            cap: LineCap::Butt,
            join: LineJoin::Miter,
            miter_limit: 4.0,
            dash: Vec::new(),
            dash_offset: 0.0,
        }
    }
}

impl StrokeStyle {
    pub fn new(width: f32) -> Self {
        Self {
            width: width.max(0.0),
            ..Self::default()
        }
    }

    pub fn cap(mut self, cap: LineCap) -> Self {
        self.cap = cap;
        self
    }

    pub fn join(mut self, join: LineJoin) -> Self {
        self.join = join;
        self
    }

    pub fn miter_limit(mut self, miter_limit: f32) -> Self {
        self.miter_limit = miter_limit.max(1.0);
        self
    }

    /// Sets the stroke dash pattern and phase offset.
    ///
    /// Invalid patterns (empty, containing negative or non-finite values, or
    /// summing to `0`) are cleared and rendered as solid strokes. Valid
    /// odd-length patterns are repeated once so every backend receives an even
    /// interval count. Non-finite offsets are replaced with `0.0`.
    pub fn dash(mut self, pattern: impl Into<Vec<f32>>, offset: f32) -> Self {
        let mut pattern = pattern.into();
        if !is_valid_dash_pattern(&pattern) {
            pattern.clear();
        } else if pattern.len() % 2 == 1 {
            pattern.extend_from_within(..);
        }
        self.dash = pattern;
        self.dash_offset = if offset.is_finite() { offset } else { 0.0 };
        self
    }

    /// Returns the dash pattern validated and normalized to an even number of
    /// intervals, or an empty slice (solid stroke) if the pattern is invalid.
    ///
    /// Applies the same rules as [`StrokeStyle::dash`] even when `StrokeStyle`
    /// fields were populated directly:
    /// - Empty, negative, non-finite, or all-zero patterns return `&[]`.
    /// - Valid odd-length patterns (such as `[4.0]` or `[4.0, 2.0, 1.0]`) are
    ///   repeated once so every backend (including Android's `DashPathEffect`
    ///   and Cairo's `set_dash`) renders the same dash cycle without errors.
    pub fn normalized_dash(&self) -> Cow<'_, [f32]> {
        if !is_valid_dash_pattern(&self.dash) {
            Cow::Borrowed(&[])
        } else if self.dash.len() % 2 == 1 {
            let mut doubled = Vec::with_capacity(self.dash.len() * 2);
            doubled.extend_from_slice(&self.dash);
            doubled.extend_from_slice(&self.dash);
            Cow::Owned(doubled)
        } else {
            Cow::Borrowed(&self.dash)
        }
    }

    /// Returns [`Self::dash_offset`] if finite, or `0.0` otherwise.
    pub fn normalized_dash_offset(&self) -> f32 {
        if self.dash_offset.is_finite() {
            self.dash_offset
        } else {
            0.0
        }
    }
}

fn is_valid_dash_pattern(pattern: &[f32]) -> bool {
    if pattern.is_empty() {
        return false;
    }
    let mut sum = 0.0f64;
    for &v in pattern {
        if !v.is_finite() || v < 0.0 {
            return false;
        }
        sum += v as f64;
    }
    sum.is_finite() && sum > 0.0
}

/// A single geometric verb inside a [`Path`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PathSegment {
    MoveTo(Point),
    LineTo(Point),
    QuadTo { control: Point, to: Point },
    CubicTo { c1: Point, c2: Point, to: Point },
    Close,
}

/// A backend-agnostic 2D vector path built from lines and Bézier curves.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Path {
    segments: Vec<PathSegment>,
}

impl Path {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_empty(&self) -> bool {
        self.segments.is_empty()
    }

    pub fn segments(&self) -> &[PathSegment] {
        &self.segments
    }

    /// Returns a backend-ready segment sequence where every drawing verb
    /// (`LineTo`, `QuadTo`, `CubicTo`) is guaranteed to have an open subpath.
    ///
    /// After [`Path::close`], the current point returns to the closed
    /// subpath's start point; if a drawing verb follows without an explicit
    /// `MoveTo`, a `MoveTo(current)` is inserted so every backend (including
    /// Direct2D, whose `EndFigure` leaves no open figure) continues from that
    /// start point identically. A leading drawing verb with no prior `MoveTo`
    /// starts at [`Point::ZERO`]. Redundant `Close` verbs with no open subpath
    /// are omitted.
    pub fn normalized_segments(&self) -> Vec<PathSegment> {
        let mut out = Vec::with_capacity(self.segments.len());
        let mut subpath_open = false;
        let mut current = Point::ZERO;
        let mut subpath_start = Point::ZERO;

        for &segment in &self.segments {
            match segment {
                PathSegment::MoveTo(p) => {
                    out.push(PathSegment::MoveTo(p));
                    subpath_open = true;
                    current = p;
                    subpath_start = p;
                }
                PathSegment::LineTo(p) => {
                    if !subpath_open {
                        out.push(PathSegment::MoveTo(current));
                        subpath_open = true;
                        subpath_start = current;
                    }
                    out.push(PathSegment::LineTo(p));
                    current = p;
                }
                PathSegment::QuadTo { control, to } => {
                    if !subpath_open {
                        out.push(PathSegment::MoveTo(current));
                        subpath_open = true;
                        subpath_start = current;
                    }
                    out.push(PathSegment::QuadTo { control, to });
                    current = to;
                }
                PathSegment::CubicTo { c1, c2, to } => {
                    if !subpath_open {
                        out.push(PathSegment::MoveTo(current));
                        subpath_open = true;
                        subpath_start = current;
                    }
                    out.push(PathSegment::CubicTo { c1, c2, to });
                    current = to;
                }
                PathSegment::Close => {
                    if subpath_open {
                        out.push(PathSegment::Close);
                        subpath_open = false;
                        current = subpath_start;
                    }
                }
            }
        }
        out
    }

    pub fn move_to(&mut self, point: Point) -> &mut Self {
        self.segments.push(PathSegment::MoveTo(point));
        self
    }

    pub fn line_to(&mut self, point: Point) -> &mut Self {
        self.segments.push(PathSegment::LineTo(point));
        self
    }

    pub fn quad_to(&mut self, control: Point, to: Point) -> &mut Self {
        self.segments.push(PathSegment::QuadTo { control, to });
        self
    }

    pub fn cubic_to(&mut self, c1: Point, c2: Point, to: Point) -> &mut Self {
        self.segments.push(PathSegment::CubicTo { c1, c2, to });
        self
    }

    pub fn close(&mut self) -> &mut Self {
        self.segments.push(PathSegment::Close);
        self
    }

    /// Appends a closed axis-aligned rectangle subpath.
    pub fn rect(&mut self, rect: Rect) -> &mut Self {
        self.move_to(Point::new(rect.x, rect.y))
            .line_to(Point::new(rect.right(), rect.y))
            .line_to(Point::new(rect.right(), rect.bottom()))
            .line_to(Point::new(rect.x, rect.bottom()))
            .close()
    }

    /// Appends a circular arc centered at `center` with the given `radius`.
    ///
    /// Angles are in radians, measured clockwise from the positive x-axis
    /// (`0` is 3 o'clock, `FRAC_PI_2` is 6 o'clock, `-FRAC_PI_2` is 12 o'clock).
    /// When `connect_to_current` is `false`, the arc starts with a `MoveTo`;
    /// otherwise it connects with a `LineTo` from the current point.
    pub fn arc(
        &mut self,
        center: Point,
        radius: f32,
        start_angle: f32,
        sweep_angle: f32,
        connect_to_current: bool,
    ) -> &mut Self {
        if radius <= 0.0 || sweep_angle == 0.0 {
            return self;
        }
        let sweep = sweep_angle.clamp(-std::f32::consts::TAU, std::f32::consts::TAU);
        let steps = (sweep.abs() / FRAC_PI_2).ceil().max(1.0) as usize;
        let step_angle = sweep / steps as f32;
        let k = (4.0 / 3.0) * (step_angle * 0.25).tan();

        let start = Point::new(
            center.x + radius * start_angle.cos(),
            center.y + radius * start_angle.sin(),
        );
        if connect_to_current {
            self.line_to(start);
        } else {
            self.move_to(start);
        }

        let mut angle = start_angle;
        for _ in 0..steps {
            let next_angle = angle + step_angle;
            let (sin0, cos0) = angle.sin_cos();
            let (sin1, cos1) = next_angle.sin_cos();

            let p0 = Point::new(center.x + radius * cos0, center.y + radius * sin0);
            let p1 = Point::new(center.x + radius * cos1, center.y + radius * sin1);
            let c1 = Point::new(p0.x - k * radius * sin0, p0.y + k * radius * cos0);
            let c2 = Point::new(p1.x + k * radius * sin1, p1.y - k * radius * cos1);
            self.cubic_to(c1, c2, p1);
            angle = next_angle;
        }
        self
    }

    /// Appends a closed circle subpath.
    pub fn circle(&mut self, center: Point, radius: f32) -> &mut Self {
        self.arc(center, radius, 0.0, std::f32::consts::TAU, false)
            .close()
    }
}

/// Immediate-mode 2D drawing context provided to a [`Canvas`] draw callback.
///
/// ### State stack contract
/// - [`DrawContext::restore`] with no matching [`DrawContext::save`] in the
///   current draw callback is a no-op (it never pops caller-owned native state
///   or poisons the underlying graphics context).
/// - Any outstanding [`DrawContext::save`] calls remaining when the draw
///   callback returns are automatically unwound by the backend.
pub trait DrawContext {
    fn save(&mut self);
    fn restore(&mut self);

    fn translate(&mut self, dx: f32, dy: f32);
    fn scale(&mut self, sx: f32, sy: f32);
    fn rotate(&mut self, radians: f32);

    fn clip_rect(&mut self, rect: Rect);
    fn clip_path(&mut self, path: &Path);

    fn draw_line(&mut self, from: Point, to: Point, color: Color, stroke: &StrokeStyle);
    fn fill_rect(&mut self, rect: Rect, color: Color);
    fn stroke_rect(&mut self, rect: Rect, color: Color, stroke: &StrokeStyle);
    fn fill_rounded_rect(&mut self, rect: Rect, radius: f32, color: Color);
    fn stroke_rounded_rect(&mut self, rect: Rect, radius: f32, color: Color, stroke: &StrokeStyle);
    fn fill_oval(&mut self, rect: Rect, color: Color);
    fn stroke_oval(&mut self, rect: Rect, color: Color, stroke: &StrokeStyle);
    fn fill_path(&mut self, path: &Path, color: Color);
    fn stroke_path(&mut self, path: &Path, color: Color, stroke: &StrokeStyle);
}

/// A native 2D drawing surface.
///
/// The `draw` callback runs in logical pixels with `(0.0, 0.0)` at the top-left
/// corner. Signals read inside `draw` are automatically tracked; changing any
/// of them invalidates and redraws the canvas.
pub trait Canvas: Component + WithModifier + Sized + 'static {
    fn new(draw: impl Fn(&mut dyn DrawContext, CanvasSize) + 'static) -> Self;
}

/// Recorded draw operation produced by [`RecordingDrawContext`].
#[derive(Clone, Debug, PartialEq)]
pub enum DrawCommand {
    Save,
    Restore,
    Translate {
        dx: f32,
        dy: f32,
    },
    Scale {
        sx: f32,
        sy: f32,
    },
    Rotate {
        radians: f32,
    },
    ClipRect(Rect),
    ClipPath(Path),
    DrawLine {
        from: Point,
        to: Point,
        color: Color,
        stroke: StrokeStyle,
    },
    FillRect {
        rect: Rect,
        color: Color,
    },
    StrokeRect {
        rect: Rect,
        color: Color,
        stroke: StrokeStyle,
    },
    FillRoundedRect {
        rect: Rect,
        radius: f32,
        color: Color,
    },
    StrokeRoundedRect {
        rect: Rect,
        radius: f32,
        color: Color,
        stroke: StrokeStyle,
    },
    FillOval {
        rect: Rect,
        color: Color,
    },
    StrokeOval {
        rect: Rect,
        color: Color,
        stroke: StrokeStyle,
    },
    FillPath {
        path: Path,
        color: Color,
    },
    StrokePath {
        path: Path,
        color: Color,
        stroke: StrokeStyle,
    },
}

/// A [`DrawContext`] that records commands into a `Vec<DrawCommand>`.
///
/// Useful for headless testing (`MockPlatform`) and for backends that replay
/// recorded commands in a batch.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RecordingDrawContext {
    commands: Vec<DrawCommand>,
}

impl RecordingDrawContext {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn commands(&self) -> &[DrawCommand] {
        &self.commands
    }

    pub fn into_commands(self) -> Vec<DrawCommand> {
        self.commands
    }
}

impl DrawContext for RecordingDrawContext {
    fn save(&mut self) {
        self.commands.push(DrawCommand::Save);
    }

    fn restore(&mut self) {
        self.commands.push(DrawCommand::Restore);
    }

    fn translate(&mut self, dx: f32, dy: f32) {
        self.commands.push(DrawCommand::Translate { dx, dy });
    }

    fn scale(&mut self, sx: f32, sy: f32) {
        self.commands.push(DrawCommand::Scale { sx, sy });
    }

    fn rotate(&mut self, radians: f32) {
        self.commands.push(DrawCommand::Rotate { radians });
    }

    fn clip_rect(&mut self, rect: Rect) {
        self.commands.push(DrawCommand::ClipRect(rect));
    }

    fn clip_path(&mut self, path: &Path) {
        self.commands.push(DrawCommand::ClipPath(path.clone()));
    }

    fn draw_line(&mut self, from: Point, to: Point, color: Color, stroke: &StrokeStyle) {
        self.commands.push(DrawCommand::DrawLine {
            from,
            to,
            color,
            stroke: stroke.clone(),
        });
    }

    fn fill_rect(&mut self, rect: Rect, color: Color) {
        self.commands.push(DrawCommand::FillRect { rect, color });
    }

    fn stroke_rect(&mut self, rect: Rect, color: Color, stroke: &StrokeStyle) {
        self.commands.push(DrawCommand::StrokeRect {
            rect,
            color,
            stroke: stroke.clone(),
        });
    }

    fn fill_rounded_rect(&mut self, rect: Rect, radius: f32, color: Color) {
        self.commands.push(DrawCommand::FillRoundedRect {
            rect,
            radius,
            color,
        });
    }

    fn stroke_rounded_rect(&mut self, rect: Rect, radius: f32, color: Color, stroke: &StrokeStyle) {
        self.commands.push(DrawCommand::StrokeRoundedRect {
            rect,
            radius,
            color,
            stroke: stroke.clone(),
        });
    }

    fn fill_oval(&mut self, rect: Rect, color: Color) {
        self.commands.push(DrawCommand::FillOval { rect, color });
    }

    fn stroke_oval(&mut self, rect: Rect, color: Color, stroke: &StrokeStyle) {
        self.commands.push(DrawCommand::StrokeOval {
            rect,
            color,
            stroke: stroke.clone(),
        });
    }

    fn fill_path(&mut self, path: &Path, color: Color) {
        self.commands.push(DrawCommand::FillPath {
            path: path.clone(),
            color,
        });
    }

    fn stroke_path(&mut self, path: &Path, color: Color, stroke: &StrokeStyle) {
        self.commands.push(DrawCommand::StrokePath {
            path: path.clone(),
            color,
            stroke: stroke.clone(),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_arc_generates_cubic_segments_ending_at_expected_point() {
        let mut path = Path::new();
        path.arc(Point::new(50.0, 50.0), 40.0, -FRAC_PI_2, FRAC_PI_2, false);
        assert_eq!(path.segments().len(), 2);
        match path.segments()[0] {
            PathSegment::MoveTo(p) => {
                assert!((p.x - 50.0).abs() < 1e-4);
                assert!((p.y - 10.0).abs() < 1e-4);
            }
            other => panic!("expected MoveTo, got {other:?}"),
        }
        match path.segments()[1] {
            PathSegment::CubicTo { to, .. } => {
                assert!((to.x - 90.0).abs() < 1e-4);
                assert!((to.y - 50.0).abs() < 1e-4);
            }
            other => panic!("expected CubicTo, got {other:?}"),
        }
    }

    #[test]
    fn recording_draw_context_captures_commands_in_order() {
        let mut ctx = RecordingDrawContext::new();
        ctx.save();
        ctx.translate(10.0, 20.0);
        ctx.fill_rect(Rect::new(0.0, 0.0, 30.0, 40.0), Color::Accent);
        ctx.restore();
        assert_eq!(
            ctx.commands(),
            &[
                DrawCommand::Save,
                DrawCommand::Translate { dx: 10.0, dy: 20.0 },
                DrawCommand::FillRect {
                    rect: Rect::new(0.0, 0.0, 30.0, 40.0),
                    color: Color::Accent,
                },
                DrawCommand::Restore,
            ]
        );
    }

    #[test]
    fn stroke_style_normalizes_odd_length_dash_patterns() {
        let single = StrokeStyle::new(2.0).dash([4.0], 1.0);
        assert_eq!(single.dash, vec![4.0, 4.0]);
        assert_eq!(single.normalized_dash().as_ref(), &[4.0, 4.0]);

        let triple = StrokeStyle::new(2.0).dash([4.0, 2.0, 1.0], 0.5);
        assert_eq!(triple.dash, vec![4.0, 2.0, 1.0, 4.0, 2.0, 1.0]);
        assert_eq!(
            triple.normalized_dash().as_ref(),
            &[4.0, 2.0, 1.0, 4.0, 2.0, 1.0]
        );

        let even = StrokeStyle::new(2.0).dash([6.0, 3.0], 0.0);
        assert_eq!(even.dash, vec![6.0, 3.0]);
        assert_eq!(even.normalized_dash().as_ref(), &[6.0, 3.0]);

        let direct = StrokeStyle {
            dash: vec![5.0],
            ..StrokeStyle::default()
        };
        assert_eq!(direct.normalized_dash().as_ref(), &[5.0, 5.0]);

        let empty = StrokeStyle::new(2.0).dash([], 0.0);
        assert!(empty.normalized_dash().is_empty());

        // Invalid patterns (all-zero, negative, non-finite) fall back to solid.
        assert!(StrokeStyle::new(2.0).dash([0.0, 0.0], 0.0).dash.is_empty());
        assert!(StrokeStyle::new(2.0).dash([-2.0, 4.0], 0.0).dash.is_empty());
        assert!(
            StrokeStyle::new(2.0)
                .dash([f32::NAN, 2.0], f32::INFINITY)
                .dash
                .is_empty()
        );
        assert_eq!(
            StrokeStyle::new(2.0).dash([4.0, 2.0], f32::NAN).dash_offset,
            0.0
        );

        let direct_zero = StrokeStyle {
            dash: vec![0.0, 0.0],
            dash_offset: f32::NAN,
            ..StrokeStyle::default()
        };
        assert!(direct_zero.normalized_dash().is_empty());
        assert_eq!(direct_zero.normalized_dash_offset(), 0.0);

        let direct_neg = StrokeStyle {
            dash: vec![-1.0, 3.0],
            ..StrokeStyle::default()
        };
        assert!(direct_neg.normalized_dash().is_empty());
    }

    #[test]
    fn path_normalized_segments_continues_closed_subpath_from_start() {
        let mut path = Path::new();
        path.rect(Rect::new(5.0, 5.0, 10.0, 10.0))
            .line_to(Point::new(30.0, 5.0))
            .close()
            .quad_to(Point::new(20.0, 20.0), Point::new(40.0, 5.0));

        let segs = path.normalized_segments();
        assert_eq!(
            segs,
            vec![
                PathSegment::MoveTo(Point::new(5.0, 5.0)),
                PathSegment::LineTo(Point::new(15.0, 5.0)),
                PathSegment::LineTo(Point::new(15.0, 15.0)),
                PathSegment::LineTo(Point::new(5.0, 15.0)),
                PathSegment::Close,
                PathSegment::MoveTo(Point::new(5.0, 5.0)),
                PathSegment::LineTo(Point::new(30.0, 5.0)),
                PathSegment::Close,
                PathSegment::MoveTo(Point::new(5.0, 5.0)),
                PathSegment::QuadTo {
                    control: Point::new(20.0, 20.0),
                    to: Point::new(40.0, 5.0),
                },
            ]
        );
    }
}
