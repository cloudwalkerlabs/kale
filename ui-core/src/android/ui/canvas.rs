//! Android [`Canvas`](crate::widgets::Canvas) backed by
//! `io.cloudwalkerlabs.reactive.ReactiveCanvasView` (`android.graphics.Canvas`).

use crate::android::JavaObject;
use crate::android::java::{app_class, check, keep_app_class, with_env};
use crate::widgets::{
    self, CanvasSize, Color, DrawContext, LineCap, LineJoin, Modifier, NativeView, Path,
    PathSegment, Point, Rect, StrokeStyle, WithModifier,
};
use jni::objects::{JClass, JObject, JValue};
use jni::strings::JNIString;
use jni::sys::{jfloat, jlong};
use jni::{Env, EnvUnowned, NativeMethod};
use reactive_core::{Component, FunctionTracker, SetupContext};
use std::ffi::c_void;
use std::rc::Rc;

const CLASS: &str = "io/cloudwalkerlabs/reactive/ReactiveCanvasView";

const OP_SAVE: i32 = 1;
const OP_RESTORE: i32 = 2;
const OP_TRANSLATE: i32 = 3;
const OP_SCALE: i32 = 4;
const OP_ROTATE: i32 = 5;
const OP_CLIP_RECT: i32 = 6;
const OP_CLIP_PATH: i32 = 7;
const OP_DRAW_LINE: i32 = 8;
const OP_FILL_RECT: i32 = 9;
const OP_STROKE_RECT: i32 = 10;
const OP_FILL_ROUNDED_RECT: i32 = 11;
const OP_STROKE_ROUNDED_RECT: i32 = 12;
const OP_FILL_OVAL: i32 = 13;
const OP_STROKE_OVAL: i32 = 14;
const OP_FILL_PATH: i32 = 15;
const OP_STROKE_PATH: i32 = 16;

const SEG_MOVE_TO: i32 = 0;
const SEG_LINE_TO: i32 = 1;
const SEG_QUAD_TO: i32 = 2;
const SEG_CUBIC_TO: i32 = 3;
const SEG_CLOSE: i32 = 4;

struct AndroidCanvasState {
    view: JavaObject,
    draw: Rc<dyn Fn(&mut dyn DrawContext, CanvasSize)>,
    tracker: FunctionTracker,
}

struct EncodedCanvas<'a> {
    view: &'a JavaObject,
    ints: Vec<i32>,
    floats: Vec<f32>,
    save_depth: usize,
}

impl<'a> EncodedCanvas<'a> {
    fn new(view: &'a JavaObject) -> Self {
        Self {
            view,
            ints: Vec::new(),
            floats: Vec::new(),
            save_depth: 0,
        }
    }

    fn finish(&mut self) {
        while self.save_depth > 0 {
            self.restore();
        }
    }

    fn argb(&self, color: Color) -> i32 {
        super::label::native_color(self.view, color) as i32
    }

    fn push_stroke_header(&mut self, color: Color, stroke: &StrokeStyle) {
        self.ints.push(self.argb(color));
        self.ints.push(match stroke.cap {
            LineCap::Butt => 0,
            LineCap::Round => 1,
            LineCap::Square => 2,
        });
        self.ints.push(match stroke.join {
            LineJoin::Miter => 0,
            LineJoin::Round => 1,
            LineJoin::Bevel => 2,
        });
        let dash = stroke.normalized_dash();
        self.ints.push(dash.len() as i32);
    }

    fn push_stroke_floats(&mut self, stroke: &StrokeStyle) {
        let dash = stroke.normalized_dash();
        self.floats.push(stroke.width);
        self.floats.push(stroke.miter_limit);
        if !dash.is_empty() {
            self.floats.extend_from_slice(&dash);
            self.floats.push(stroke.normalized_dash_offset());
        }
    }

    fn push_path(&mut self, path: &Path) {
        let segments = path.normalized_segments();
        self.ints.push(segments.len() as i32);
        for segment in segments {
            match segment {
                PathSegment::MoveTo(p) => {
                    self.ints.push(SEG_MOVE_TO);
                    self.floats.extend_from_slice(&[p.x, p.y]);
                }
                PathSegment::LineTo(p) => {
                    self.ints.push(SEG_LINE_TO);
                    self.floats.extend_from_slice(&[p.x, p.y]);
                }
                PathSegment::QuadTo { control, to } => {
                    self.ints.push(SEG_QUAD_TO);
                    self.floats
                        .extend_from_slice(&[control.x, control.y, to.x, to.y]);
                }
                PathSegment::CubicTo { c1, c2, to } => {
                    self.ints.push(SEG_CUBIC_TO);
                    self.floats
                        .extend_from_slice(&[c1.x, c1.y, c2.x, c2.y, to.x, to.y]);
                }
                PathSegment::Close => {
                    self.ints.push(SEG_CLOSE);
                }
            }
        }
    }
}

impl DrawContext for EncodedCanvas<'_> {
    fn save(&mut self) {
        self.save_depth += 1;
        self.ints.push(OP_SAVE);
    }

    fn restore(&mut self) {
        if self.save_depth == 0 {
            return;
        }
        self.save_depth -= 1;
        self.ints.push(OP_RESTORE);
    }

    fn translate(&mut self, dx: f32, dy: f32) {
        self.ints.push(OP_TRANSLATE);
        self.floats.extend_from_slice(&[dx, dy]);
    }

    fn scale(&mut self, sx: f32, sy: f32) {
        self.ints.push(OP_SCALE);
        self.floats.extend_from_slice(&[sx, sy]);
    }

    fn rotate(&mut self, radians: f32) {
        self.ints.push(OP_ROTATE);
        self.floats.push(radians);
    }

    fn clip_rect(&mut self, rect: Rect) {
        self.ints.push(OP_CLIP_RECT);
        self.floats
            .extend_from_slice(&[rect.x, rect.y, rect.width, rect.height]);
    }

    fn clip_path(&mut self, path: &Path) {
        self.ints.push(OP_CLIP_PATH);
        self.push_path(path);
    }

    fn draw_line(&mut self, from: Point, to: Point, color: Color, stroke: &StrokeStyle) {
        self.ints.push(OP_DRAW_LINE);
        self.push_stroke_header(color, stroke);
        self.floats.extend_from_slice(&[from.x, from.y, to.x, to.y]);
        self.push_stroke_floats(stroke);
    }

    fn fill_rect(&mut self, rect: Rect, color: Color) {
        self.ints.push(OP_FILL_RECT);
        self.ints.push(self.argb(color));
        self.floats
            .extend_from_slice(&[rect.x, rect.y, rect.width, rect.height]);
    }

    fn stroke_rect(&mut self, rect: Rect, color: Color, stroke: &StrokeStyle) {
        self.ints.push(OP_STROKE_RECT);
        self.push_stroke_header(color, stroke);
        self.floats
            .extend_from_slice(&[rect.x, rect.y, rect.width, rect.height]);
        self.push_stroke_floats(stroke);
    }

    fn fill_rounded_rect(&mut self, rect: Rect, radius: f32, color: Color) {
        self.ints.push(OP_FILL_ROUNDED_RECT);
        self.ints.push(self.argb(color));
        self.floats
            .extend_from_slice(&[rect.x, rect.y, rect.width, rect.height, radius]);
    }

    fn stroke_rounded_rect(&mut self, rect: Rect, radius: f32, color: Color, stroke: &StrokeStyle) {
        self.ints.push(OP_STROKE_ROUNDED_RECT);
        self.push_stroke_header(color, stroke);
        self.floats
            .extend_from_slice(&[rect.x, rect.y, rect.width, rect.height, radius]);
        self.push_stroke_floats(stroke);
    }

    fn fill_oval(&mut self, rect: Rect, color: Color) {
        self.ints.push(OP_FILL_OVAL);
        self.ints.push(self.argb(color));
        self.floats
            .extend_from_slice(&[rect.x, rect.y, rect.width, rect.height]);
    }

    fn stroke_oval(&mut self, rect: Rect, color: Color, stroke: &StrokeStyle) {
        self.ints.push(OP_STROKE_OVAL);
        self.push_stroke_header(color, stroke);
        self.floats
            .extend_from_slice(&[rect.x, rect.y, rect.width, rect.height]);
        self.push_stroke_floats(stroke);
    }

    fn fill_path(&mut self, path: &Path, color: Color) {
        self.ints.push(OP_FILL_PATH);
        self.ints.push(self.argb(color));
        self.push_path(path);
    }

    fn stroke_path(&mut self, path: &Path, color: Color, stroke: &StrokeStyle) {
        self.ints.push(OP_STROKE_PATH);
        self.push_stroke_header(color, stroke);
        self.push_path(path);
        self.push_stroke_floats(stroke);
    }
}

/// Registers `ReactiveCanvasView` native methods if the class is present in the
/// app's Android AAR. Missing classes are ignored during `JNI_OnLoad` so apps
/// pinned to an older AAR that never mount a [`Canvas`] continue to start up.
pub(crate) fn try_register_natives(env: &mut Env) {
    let Ok(found) = env.find_class(JNIString::new(CLASS)) else {
        let _ = env.exception_clear();
        return;
    };
    let name = JNIString::new("nativeDraw");
    let sig = JNIString::new("(JLandroid/graphics/Canvas;FF)V");
    let methods =
        [unsafe { NativeMethod::from_raw_parts(&name, &sig, native_draw as *mut c_void) }];
    let result = unsafe { env.register_native_methods(&found, &methods) };
    check(env, result, CLASS);
    keep_app_class(env, CLASS, &found);
}

extern "system" fn native_draw(
    _env: EnvUnowned,
    _class: JClass,
    handle: jlong,
    canvas: JObject,
    width_dp: jfloat,
    height_dp: jfloat,
) {
    if handle == 0 {
        return;
    }
    let state = unsafe { &*(handle as *const AndroidCanvasState) };
    let size = CanvasSize::new(width_dp, height_dp);
    let mut encoded = EncodedCanvas::new(&state.view);
    state
        .tracker
        .run_tracking(|| (state.draw)(&mut encoded, size));
    encoded.finish();
    if encoded.ints.is_empty() {
        return;
    }

    with_env(|env| {
        let int_arr = env.new_int_array(encoded.ints.len());
        let int_arr = check(env, int_arr, "canvas int array");
        let int_res = int_arr.set_region(env, 0, &encoded.ints);
        check(env, int_res, "set canvas int array");
        let float_arr = env.new_float_array(encoded.floats.len());
        let float_arr = check(env, float_arr, "canvas float array");
        let float_res = float_arr.set_region(env, 0, &encoded.floats);
        check(env, float_res, "set canvas float array");

        let result = env.call_method(
            state.view.as_obj(),
            jni::jni_str!("replay"),
            jni::jni_sig!("(Landroid/graphics/Canvas;[I[F)V"),
            &[
                JValue::Object(&canvas),
                JValue::Object(&int_arr),
                JValue::Object(&float_arr),
            ],
        );
        check(env, result, "ReactiveCanvasView.replay");
        env.delete_local_ref(int_arr);
        env.delete_local_ref(float_arr);
    });
}

pub struct Canvas(NativeView<JavaObject, super::CanvasView>);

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
                |ctx| {
                    if app_class(CLASS).is_none() {
                        panic!(
                            "Canvas requires Java class `{CLASS}`, which was not found in the \
                             Android AAR at startup; update `io.cloudwalkerlabs.reactive:android-lib` \
                             to a version that includes ReactiveCanvasView"
                        );
                    }
                    super::CanvasView(super::new_view(ctx, CLASS))
                },
                JavaObject::from,
                |_, _| {},
                Modifier::default(),
                &super::VIEW_REGISTRY_KEY,
            )
            .bind_setup(move |view, ctx| {
                let invalidate_view = view.0.clone();
                let tracker = ctx.create_fn_tracking(move || {
                    invalidate_view.call_void("invalidate", "()V", &[]);
                });
                let state = Box::new(AndroidCanvasState {
                    view: view.0.clone(),
                    draw: draw.clone(),
                    tracker,
                });
                let handle = Box::into_raw(state);
                view.set_long_field("nativeHandle", handle as jlong);
                let cleanup_view = view.0.clone();
                ctx.on_cleanup(move || {
                    cleanup_view.set_long_field("nativeHandle", 0);
                    drop(unsafe { Box::from_raw(handle) });
                });
            }),
        )
    }
}
