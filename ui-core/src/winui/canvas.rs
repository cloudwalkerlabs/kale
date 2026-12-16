//! WinUI 3 [`Canvas`](crate::widgets::Canvas) backed by Direct2D
//! (`ID2D1RenderTarget` over a WIC bitmap) presented via a WinUI
//! `BitmapImage` (PNG-encoded to preserve alpha).

use crate::widgets::{
    self, COLOR_SCHEME, CanvasSize, Color, ColorScheme, DrawContext, LineCap, LineJoin, Modifier,
    NativeView, Path, PathSegment, Point, Rect, StrokeStyle, WithModifier,
};
use naui_winui3::Microsoft::UI::Xaml::Controls::{Border, Image as XamlImage};
use naui_winui3::Microsoft::UI::Xaml::Media::Imaging::BitmapImage;
use naui_winui3::Microsoft::UI::Xaml::Media::{SolidColorBrush, Stretch};
use naui_winui3::Microsoft::UI::Xaml::SizeChangedEventHandler;
use reactive_core::{Component, FunctionTracker, SetupContext, Signal};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapEncoder, BitmapPixelFormat};
use windows::Storage::Streams::InMemoryRandomAccessStream;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_BEZIER_SEGMENT, D2D1_COLOR_F,
    D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_CLOSED,
    D2D1_FIGURE_END_OPEN, D2D1_FILL_MODE_WINDING, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_CAP_STYLE_FLAT, D2D1_CAP_STYLE_ROUND,
    D2D1_CAP_STYLE_SQUARE, D2D1_DASH_STYLE_CUSTOM, D2D1_DASH_STYLE_SOLID, D2D1_ELLIPSE,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_LAYER_OPTIONS_NONE, D2D1_LAYER_PARAMETERS,
    D2D1_LINE_JOIN_BEVEL, D2D1_LINE_JOIN_MITER, D2D1_LINE_JOIN_ROUND,
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_DEFAULT, D2D1_RENDER_TARGET_USAGE_NONE,
    D2D1_ROUNDED_RECT, D2D1_STROKE_STYLE_PROPERTIES, D2D1CreateFactory, ID2D1Factory,
    ID2D1Geometry, ID2D1PathGeometry, ID2D1RenderTarget, ID2D1SolidColorBrush, ID2D1StrokeStyle,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory,
    WICBitmapCacheOnLoad, WICBitmapLockRead, WICRect,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows_core::{Interface, Result as WinResult};
use windows_numerics::{Matrix3x2, Vector2};

#[derive(Clone, Copy)]
enum ClipEntry {
    AxisAligned,
    Layer,
}

struct SavedState {
    transform: Matrix3x2,
    clip_depth: usize,
}

struct D2dDrawContext<'a> {
    factory: &'a ID2D1Factory,
    target: &'a ID2D1RenderTarget,
    scheme: ColorScheme,
    transform: Matrix3x2,
    state_stack: Vec<SavedState>,
    clips: Vec<ClipEntry>,
}

impl<'a> D2dDrawContext<'a> {
    fn new(factory: &'a ID2D1Factory, target: &'a ID2D1RenderTarget, scheme: ColorScheme) -> Self {
        Self {
            factory,
            target,
            scheme,
            transform: Matrix3x2::identity(),
            state_stack: Vec::new(),
            clips: Vec::new(),
        }
    }

    fn finish(&mut self) {
        while let Some(clip) = self.clips.pop() {
            unsafe {
                match clip {
                    ClipEntry::AxisAligned => self.target.PopAxisAlignedClip(),
                    ClipEntry::Layer => self.target.PopLayer(),
                }
            }
        }
    }

    fn resolve_color(&self, color: Color) -> D2D1_COLOR_F {
        let (r, g, b, a) = match color {
            Color::Rgba { r, g, b, a } => (r, g, b, a),
            Color::Label => match self.scheme {
                ColorScheme::Dark => (0.95, 0.96, 0.98, 1.0),
                ColorScheme::Light => (0.12, 0.14, 0.18, 1.0),
            },
            Color::SecondaryLabel => match self.scheme {
                ColorScheme::Dark => (0.68, 0.72, 0.78, 1.0),
                ColorScheme::Light => (0.40, 0.44, 0.50, 1.0),
            },
            Color::Background => match self.scheme {
                ColorScheme::Dark => (0.12, 0.12, 0.12, 1.0),
                ColorScheme::Light => (0.98, 0.98, 0.98, 1.0),
            },
            Color::SecondaryBackground => match self.scheme {
                ColorScheme::Dark => (0.18, 0.18, 0.18, 1.0),
                ColorScheme::Light => (0.94, 0.94, 0.94, 1.0),
            },
            Color::Accent
            | Color::Selection
            | Color::OnAccent
            | Color::OnSelection
            | Color::InverseSurface => {
                let resolved = super::label::color_brush(color)
                    .and_then(|brush| brush.cast::<SolidColorBrush>())
                    .and_then(|brush| brush.Color());
                match resolved {
                    Ok(c) => (
                        f32::from(c.R) / 255.0,
                        f32::from(c.G) / 255.0,
                        f32::from(c.B) / 255.0,
                        f32::from(c.A) / 255.0,
                    ),
                    Err(_) if matches!(color, Color::Accent | Color::Selection) => {
                        (0.0, 0.40, 0.75, 1.0)
                    }
                    Err(_) => (1.0, 1.0, 1.0, 1.0),
                }
            }
            Color::Destructive => (0.77, 0.17, 0.11, 1.0),
            Color::Separator => match self.scheme {
                ColorScheme::Dark => (1.0, 1.0, 1.0, 0.15),
                ColorScheme::Light => (0.0, 0.0, 0.0, 0.15),
            },
        };
        D2D1_COLOR_F { r, g, b, a }
    }

    fn brush(&self, color: Color) -> WinResult<ID2D1SolidColorBrush> {
        let c = self.resolve_color(color);
        unsafe { self.target.CreateSolidColorBrush(&c, None) }
    }

    fn stroke_style(&self, stroke: &StrokeStyle) -> WinResult<ID2D1StrokeStyle> {
        let cap = match stroke.cap {
            LineCap::Butt => D2D1_CAP_STYLE_FLAT,
            LineCap::Round => D2D1_CAP_STYLE_ROUND,
            LineCap::Square => D2D1_CAP_STYLE_SQUARE,
        };
        let join = match stroke.join {
            LineJoin::Miter => D2D1_LINE_JOIN_MITER,
            LineJoin::Round => D2D1_LINE_JOIN_ROUND,
            LineJoin::Bevel => D2D1_LINE_JOIN_BEVEL,
        };
        let width = stroke.width.max(1e-4);
        let dash = stroke.normalized_dash();
        let props = D2D1_STROKE_STYLE_PROPERTIES {
            startCap: cap,
            endCap: cap,
            dashCap: cap,
            lineJoin: join,
            miterLimit: stroke.miter_limit,
            dashStyle: if dash.is_empty() {
                D2D1_DASH_STYLE_SOLID
            } else {
                D2D1_DASH_STYLE_CUSTOM
            },
            dashOffset: stroke.dash_offset / width,
        };
        let dashes: Vec<f32> = dash.iter().map(|&d| d / width).collect();
        let dashes_opt = (!dashes.is_empty()).then_some(dashes.as_slice());
        unsafe { self.factory.CreateStrokeStyle(&props, dashes_opt) }
    }

    fn build_path(&self, path: &Path, filled: bool) -> WinResult<ID2D1PathGeometry> {
        let geometry = unsafe { self.factory.CreatePathGeometry()? };
        let sink = unsafe { geometry.Open()? };
        // Match Cairo, Core Graphics, and Android nonzero winding fill rule
        // for both `fill_path` and `clip_path`.
        unsafe { sink.SetFillMode(D2D1_FILL_MODE_WINDING) };
        let mut figure_open = false;
        let mut current = Point::ZERO;
        let mut subpath_start = Point::ZERO;
        let begin_mode = if filled {
            D2D1_FIGURE_BEGIN_FILLED
        } else {
            D2D1_FIGURE_BEGIN_HOLLOW
        };

        for segment in path.segments() {
            match *segment {
                PathSegment::MoveTo(p) => {
                    if figure_open {
                        unsafe { sink.EndFigure(D2D1_FIGURE_END_OPEN) };
                    }
                    unsafe {
                        sink.BeginFigure(Vector2 { X: p.x, Y: p.y }, begin_mode);
                    }
                    figure_open = true;
                    current = p;
                    subpath_start = p;
                }
                PathSegment::LineTo(p) => {
                    if !figure_open {
                        unsafe {
                            sink.BeginFigure(Vector2 { X: p.x, Y: p.y }, begin_mode);
                        }
                        figure_open = true;
                        subpath_start = p;
                    } else {
                        unsafe { sink.AddLine(Vector2 { X: p.x, Y: p.y }) };
                    }
                    current = p;
                }
                PathSegment::QuadTo { control, to } => {
                    let c1 = Vector2 {
                        X: current.x + (2.0 / 3.0) * (control.x - current.x),
                        Y: current.y + (2.0 / 3.0) * (control.y - current.y),
                    };
                    let c2 = Vector2 {
                        X: to.x + (2.0 / 3.0) * (control.x - to.x),
                        Y: to.y + (2.0 / 3.0) * (control.y - to.y),
                    };
                    if figure_open {
                        unsafe {
                            sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                                point1: c1,
                                point2: c2,
                                point3: Vector2 { X: to.x, Y: to.y },
                            });
                        }
                    }
                    current = to;
                }
                PathSegment::CubicTo { c1, c2, to } => {
                    if figure_open {
                        unsafe {
                            sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                                point1: Vector2 { X: c1.x, Y: c1.y },
                                point2: Vector2 { X: c2.x, Y: c2.y },
                                point3: Vector2 { X: to.x, Y: to.y },
                            });
                        }
                    }
                    current = to;
                }
                PathSegment::Close => {
                    if figure_open {
                        unsafe { sink.EndFigure(D2D1_FIGURE_END_CLOSED) };
                        figure_open = false;
                        current = subpath_start;
                    }
                }
            }
        }
        if figure_open {
            unsafe { sink.EndFigure(D2D1_FIGURE_END_OPEN) };
        }
        unsafe { sink.Close()? };
        Ok(geometry)
    }

    fn apply_transform(&mut self, next: Matrix3x2) {
        self.transform = next * self.transform;
        unsafe { self.target.SetTransform(&self.transform) };
    }

    fn d2d_rect(rect: Rect) -> D2D_RECT_F {
        D2D_RECT_F {
            left: rect.x,
            top: rect.y,
            right: rect.right(),
            bottom: rect.bottom(),
        }
    }

    fn is_axis_aligned_transform(&self) -> bool {
        const EPS: f32 = 1e-6;
        let m = self.transform;
        (m.M12.abs() <= EPS && m.M21.abs() <= EPS) || (m.M11.abs() <= EPS && m.M22.abs() <= EPS)
    }

    fn push_geometry_clip(&mut self, geometry: ID2D1Geometry) {
        let Ok(layer) = (unsafe { self.target.CreateLayer(None) }) else {
            return;
        };
        let params = D2D1_LAYER_PARAMETERS {
            contentBounds: D2D_RECT_F {
                left: f32::NEG_INFINITY,
                top: f32::NEG_INFINITY,
                right: f32::INFINITY,
                bottom: f32::INFINITY,
            },
            geometricMask: std::mem::ManuallyDrop::new(Some(geometry)),
            maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            maskTransform: Matrix3x2::identity(),
            opacity: 1.0,
            opacityBrush: std::mem::ManuallyDrop::new(None),
            layerOptions: D2D1_LAYER_OPTIONS_NONE,
        };
        unsafe { self.target.PushLayer(&params, &layer) };
        let _ = std::mem::ManuallyDrop::into_inner(params.geometricMask);
        let _ = std::mem::ManuallyDrop::into_inner(params.opacityBrush);
        self.clips.push(ClipEntry::Layer);
    }
}

impl DrawContext for D2dDrawContext<'_> {
    fn save(&mut self) {
        self.state_stack.push(SavedState {
            transform: self.transform,
            clip_depth: self.clips.len(),
        });
    }

    fn restore(&mut self) {
        let Some(saved) = self.state_stack.pop() else {
            return;
        };
        while self.clips.len() > saved.clip_depth {
            if let Some(clip) = self.clips.pop() {
                unsafe {
                    match clip {
                        ClipEntry::AxisAligned => self.target.PopAxisAlignedClip(),
                        ClipEntry::Layer => self.target.PopLayer(),
                    }
                }
            }
        }
        self.transform = saved.transform;
        unsafe { self.target.SetTransform(&self.transform) };
    }

    fn translate(&mut self, dx: f32, dy: f32) {
        self.apply_transform(Matrix3x2::translation(dx, dy));
    }

    fn scale(&mut self, sx: f32, sy: f32) {
        self.apply_transform(Matrix3x2 {
            M11: sx,
            M12: 0.0,
            M21: 0.0,
            M22: sy,
            M31: 0.0,
            M32: 0.0,
        });
    }

    fn rotate(&mut self, radians: f32) {
        let (s, c) = radians.sin_cos();
        self.apply_transform(Matrix3x2 {
            M11: c,
            M12: s,
            M21: -s,
            M22: c,
            M31: 0.0,
            M32: 0.0,
        });
    }

    fn clip_rect(&mut self, rect: Rect) {
        let d2d_rect = Self::d2d_rect(rect);
        if self.is_axis_aligned_transform() {
            unsafe {
                self.target
                    .PushAxisAlignedClip(&d2d_rect, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            }
            self.clips.push(ClipEntry::AxisAligned);
        } else if let Ok(geometry) = unsafe { self.factory.CreateRectangleGeometry(&d2d_rect) } {
            self.push_geometry_clip(geometry.into());
        }
    }

    fn clip_path(&mut self, path: &Path) {
        let Ok(geometry) = self.build_path(path, true) else {
            return;
        };
        self.push_geometry_clip(geometry.into());
    }

    fn draw_line(&mut self, from: Point, to: Point, color: Color, stroke: &StrokeStyle) {
        if let (Ok(brush), Ok(style)) = (self.brush(color), self.stroke_style(stroke)) {
            unsafe {
                self.target.DrawLine(
                    Vector2 {
                        X: from.x,
                        Y: from.y,
                    },
                    Vector2 { X: to.x, Y: to.y },
                    &brush,
                    stroke.width,
                    &style,
                );
            }
        }
    }

    fn fill_rect(&mut self, rect: Rect, color: Color) {
        if let Ok(brush) = self.brush(color) {
            unsafe { self.target.FillRectangle(&Self::d2d_rect(rect), &brush) };
        }
    }

    fn stroke_rect(&mut self, rect: Rect, color: Color, stroke: &StrokeStyle) {
        if let (Ok(brush), Ok(style)) = (self.brush(color), self.stroke_style(stroke)) {
            unsafe {
                self.target
                    .DrawRectangle(&Self::d2d_rect(rect), &brush, stroke.width, &style);
            }
        }
    }

    fn fill_rounded_rect(&mut self, rect: Rect, radius: f32, color: Color) {
        if let Ok(brush) = self.brush(color) {
            let rr = D2D1_ROUNDED_RECT {
                rect: Self::d2d_rect(rect),
                radiusX: radius,
                radiusY: radius,
            };
            unsafe { self.target.FillRoundedRectangle(&rr, &brush) };
        }
    }

    fn stroke_rounded_rect(&mut self, rect: Rect, radius: f32, color: Color, stroke: &StrokeStyle) {
        if let (Ok(brush), Ok(style)) = (self.brush(color), self.stroke_style(stroke)) {
            let rr = D2D1_ROUNDED_RECT {
                rect: Self::d2d_rect(rect),
                radiusX: radius,
                radiusY: radius,
            };
            unsafe {
                self.target
                    .DrawRoundedRectangle(&rr, &brush, stroke.width, &style);
            }
        }
    }

    fn fill_oval(&mut self, rect: Rect, color: Color) {
        if let Ok(brush) = self.brush(color) {
            let ellipse = D2D1_ELLIPSE {
                point: Vector2 {
                    X: rect.x + rect.width * 0.5,
                    Y: rect.y + rect.height * 0.5,
                },
                radiusX: rect.width * 0.5,
                radiusY: rect.height * 0.5,
            };
            unsafe { self.target.FillEllipse(&ellipse, &brush) };
        }
    }

    fn stroke_oval(&mut self, rect: Rect, color: Color, stroke: &StrokeStyle) {
        if let (Ok(brush), Ok(style)) = (self.brush(color), self.stroke_style(stroke)) {
            let ellipse = D2D1_ELLIPSE {
                point: Vector2 {
                    X: rect.x + rect.width * 0.5,
                    Y: rect.y + rect.height * 0.5,
                },
                radiusX: rect.width * 0.5,
                radiusY: rect.height * 0.5,
            };
            unsafe {
                self.target
                    .DrawEllipse(&ellipse, &brush, stroke.width, &style);
            }
        }
    }

    fn fill_path(&mut self, path: &Path, color: Color) {
        if let (Ok(geometry), Ok(brush)) = (self.build_path(path, true), self.brush(color)) {
            let geom: ID2D1Geometry = geometry.into();
            unsafe { self.target.FillGeometry(&geom, &brush, None) };
        }
    }

    fn stroke_path(&mut self, path: &Path, color: Color, stroke: &StrokeStyle) {
        if let (Ok(geometry), Ok(brush), Ok(style)) = (
            self.build_path(path, false),
            self.brush(color),
            self.stroke_style(stroke),
        ) {
            let geom: ID2D1Geometry = geometry.into();
            unsafe {
                self.target
                    .DrawGeometry(&geom, &brush, stroke.width, &style);
            }
        }
    }
}

struct WinCanvasState {
    image: XamlImage,
    draw: Rc<dyn Fn(&mut dyn DrawContext, CanvasSize)>,
    color_scheme: Option<Rc<dyn Signal<Value = ColorScheme>>>,
    tracker: RefCell<Option<FunctionTracker>>,
    size: RefCell<(f32, f32)>,
}

impl WinCanvasState {
    fn redraw(&self) {
        let (width, height) = *self.size.borrow();
        let px_w = width.ceil() as u32;
        let px_h = height.ceil() as u32;
        if px_w == 0 || px_h == 0 {
            return;
        }
        if let Err(err) = self.render_d2d(width, height, px_w, px_h) {
            tracing::warn!(?err, px_w, px_h, "WinUI canvas redraw failed");
        }
    }

    fn render_d2d(&self, width: f32, height: f32, px_w: u32, px_h: u32) -> WinResult<()> {
        let d2d_factory: ID2D1Factory =
            unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)? };
        let wic_factory: IWICImagingFactory =
            unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)? };
        let wic_bitmap = unsafe {
            wic_factory.CreateBitmap(
                px_w,
                px_h,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapCacheOnLoad,
            )?
        };
        let props = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            usage: D2D1_RENDER_TARGET_USAGE_NONE,
            minLevel: Default::default(),
        };
        let target = unsafe { d2d_factory.CreateWicBitmapRenderTarget(&wic_bitmap, &props)? };

        let size = CanvasSize::new(width, height);
        unsafe {
            target.BeginDraw();
            target.Clear(Some(&D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.0,
            }));
        }

        let run_draw = || {
            let scheme = self
                .color_scheme
                .as_ref()
                .map(Signal::read)
                .unwrap_or(ColorScheme::Light);
            let mut dc = D2dDrawContext::new(&d2d_factory, &target, scheme);
            (self.draw)(&mut dc, size);
            dc.finish();
        };
        match self.tracker.borrow().as_ref() {
            Some(tracker) => tracker.run_tracking(run_draw),
            None => run_draw(),
        }
        unsafe { target.EndDraw(None, None)? };

        let lock_rect = WICRect {
            X: 0,
            Y: 0,
            Width: px_w as i32,
            Height: px_h as i32,
        };
        let lock = unsafe { wic_bitmap.Lock(&lock_rect, WICBitmapLockRead.0 as u32)? };
        let stride = unsafe { lock.GetStride()? } as usize;
        let mut src_len = 0u32;
        let mut src_ptr = std::ptr::null_mut();
        unsafe { lock.GetDataPointer(&mut src_len, &mut src_ptr)? };

        let row_bytes = (px_w as usize) * 4;
        let height_rows = px_h as usize;
        let tight_len = row_bytes * height_rows;
        let src_slice = unsafe { std::slice::from_raw_parts(src_ptr, src_len as usize) };
        let packed;
        let pixel_bytes: &[u8] = if stride == row_bytes {
            &src_slice[..tight_len]
        } else {
            let mut buf = Vec::with_capacity(tight_len);
            for row in 0..height_rows {
                let start = row * stride;
                buf.extend_from_slice(&src_slice[start..start + row_bytes]);
            }
            packed = buf;
            &packed
        };

        // Encode as PNG with premultiplied BGRA8 so alpha is preserved when
        // decoded by WinUI's `BitmapImage`.
        let stream = InMemoryRandomAccessStream::new()?;
        let encoder =
            BitmapEncoder::CreateAsync(BitmapEncoder::PngEncoderId()?, &stream)?.join()?;
        encoder.SetPixelData(
            BitmapPixelFormat::Bgra8,
            BitmapAlphaMode::Premultiplied,
            px_w,
            px_h,
            96.0,
            96.0,
            pixel_bytes,
        )?;
        encoder.FlushAsync()?.join()?;
        stream.Seek(0)?;

        let bitmap = BitmapImage::new()?;
        bitmap.SetSource(&stream)?;
        self.image.SetSource(&bitmap)?;
        Ok(())
    }
}

pub struct Canvas(NativeView<super::NativeViewHandle, Border>);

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

thread_local! {
    static CANVAS_STATES: RefCell<HashMap<usize, Rc<WinCanvasState>>> = RefCell::new(HashMap::new());
}

impl widgets::Canvas for Canvas {
    fn new(draw: impl Fn(&mut dyn DrawContext, CanvasSize) + 'static) -> Self {
        let draw: Rc<dyn Fn(&mut dyn DrawContext, CanvasSize)> = Rc::new(draw);
        Self(
            NativeView::from_parts(
                |_| {
                    let host = Border::new().expect("failed to create WinUI Canvas Border");
                    let image = XamlImage::new().expect("failed to create WinUI Canvas Image");
                    super::ignore_error(image.SetStretch(Stretch::Fill));
                    super::ignore_error(host.SetChild(&image));
                    host
                },
                |host| super::to_element(&host),
                |_, _| {},
                Modifier::default(),
                &super::VIEW_REGISTRY_KEY,
            )
            .bind_setup(move |host, ctx| {
                let image = host
                    .Child()
                    .and_then(|c| c.cast::<XamlImage>())
                    .expect("Canvas Border child is Image");
                let key = host.as_raw() as usize;
                let state = Rc::new(WinCanvasState {
                    image,
                    draw: draw.clone(),
                    color_scheme: ctx.use_context(&COLOR_SCHEME),
                    tracker: RefCell::new(None),
                    size: RefCell::new((0.0, 0.0)),
                });
                let weak = Rc::downgrade(&state);
                let tracker = ctx.create_fn_tracking(move || {
                    if let Some(state) = weak.upgrade() {
                        state.redraw();
                    }
                });
                state.tracker.replace(Some(tracker));
                CANVAS_STATES.with(|map| {
                    map.borrow_mut().insert(key, state);
                });

                let on_size = SizeChangedEventHandler::new(move |_sender, args| {
                    if let Some(args) = args.as_ref()
                        && let Ok(new_size) = args.NewSize()
                    {
                        let state = CANVAS_STATES.with(|map| map.borrow().get(&key).cloned());
                        if let Some(state) = state {
                            *state.size.borrow_mut() = (new_size.Width, new_size.Height);
                            state.redraw();
                        }
                    }
                    Ok(())
                });
                let token = host.SizeChanged(&on_size).ok();
                let host_cleanup = host.clone();
                ctx.on_cleanup(move || {
                    if let Some(token) = token {
                        super::ignore_error(host_cleanup.RemoveSizeChanged(token));
                    }
                    CANVAS_STATES.with(|map| {
                        map.borrow_mut().remove(&key);
                    });
                });
            }),
        )
    }
}
