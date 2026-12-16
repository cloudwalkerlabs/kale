//! Custom layouts backed by `io.cloudwalkerlabs.reactive.ReactiveLayout`, a `ViewGroup`
//! whose `onMeasure`/`onLayout` call into a Rust [`ViewGroupLayout`].
//!
//! The Java class knows nothing about any layout algorithm. A container
//! creates the view with [`new_layout_view`], adds its children with
//! `addView`, and [`attach`]es an object that measures and places them.
//! [`Flex`](super::flex::Flex) is one such layout.

use crate::android::JavaObject;
use crate::android::app::register;
use crate::android::java::{check, with_env};
use jni::objects::{JClass, JValue};
use jni::refs::Reference;
use jni::sys::{jint, jlong};
use jni::{Env, EnvUnowned};
use jni::{bind_java_type, jni_sig};
use reactive_core::SetupContext;
use std::any::Any;
use std::ffi::c_void;
use std::rc::Rc;

const CLASS: &str = "io/cloudwalkerlabs/reactive/ReactiveLayout";

bind_java_type! {
    View => android.view.View,
    methods {
        fn measure(width_spec: jint, height_spec: jint),
        fn get_measured_width() -> jint,
        fn get_measured_height() -> jint,
        fn layout(left: jint, top: jint, right: jint, bottom: jint),
        fn force_layout(),
        fn request_layout(),
    },
}

/// Measure and layout passes of a `ReactiveLayout`, all values in pixels.
///
/// It is `Any` so a parent can tell which layout a child runs (see
/// [`attached_layout`]).
pub trait ViewGroupLayout: Any {
    /// `onMeasure`: returns the measured `(width, height)`. The result should
    /// honour both specs, e.g. through [`resolve_size`].
    fn measure(&self, width_spec: i32, height_spec: i32) -> (i32, i32);

    /// `onLayout`: positions the children within a `width` × `height` box,
    /// e.g. through [`measure_view`] and [`layout_view`].
    fn layout(&self, width: i32, height: i32);

    /// Called from `View.requestLayout()` when this layout or any descendant
    /// is invalidated. Must not re-entrantly borrow layout state.
    fn invalidate(&self) {}
}

/// Creates a `ReactiveLayout` with no layout attached yet. Until one is
/// attached it measures as small as its specs allow and places nothing.
pub fn new_layout_view(ctx: &SetupContext) -> JavaObject {
    super::new_view(ctx, CLASS)
}

/// Makes `layout` drive the measure and layout passes of `view`, a view from
/// [`new_layout_view`], until the component of `ctx` is disposed.
pub fn attach(ctx: &SetupContext, view: &JavaObject, layout: Rc<dyn ViewGroupLayout>) {
    // A thin pointer to the fat `Rc<dyn _>` fits the Java `long` field.
    let handle = Box::into_raw(Box::new(layout));
    view.set_long_field("nativeHandle", handle as jlong);
    ctx.on_cleanup({
        let view = view.clone();
        move || {
            view.set_long_field("nativeHandle", 0);
            drop(unsafe { Box::from_raw(handle) });
        }
    });
}

/// The layout [`attach`]ed to `view`, if `view` is a `ReactiveLayout` with one.
pub fn attached_layout(view: &JavaObject) -> Option<Rc<dyn ViewGroupLayout>> {
    with_env(|env| {
        let class = crate::android::java::app_class(CLASS).expect("ReactiveLayout registered");
        let is_layout = env.is_instance_of(view.as_obj(), &**class);
        if !check(env, is_layout, "is_instance_of") {
            return None;
        }
        let handle = env
            .get_field(view.as_obj(), jni::jni_str!("nativeHandle"), jni_sig!("J"))
            .and_then(|value| value.j());
        match check(env, handle, "nativeHandle") {
            0 => None,
            // Non-zero, so attached and not yet cleaned up.
            handle => Some(unsafe { &*(handle as *const Rc<dyn ViewGroupLayout>) }.clone()),
        }
    })
}

pub(crate) fn register_natives(env: &mut Env) {
    register(
        env,
        CLASS,
        &[
            ("nativeMeasure", "(JII)J", native_measure as *mut c_void),
            ("nativeLayout", "(JII)V", native_layout as *mut c_void),
            ("nativeInvalidate", "(J)V", native_invalidate as *mut c_void),
        ],
    );
}

/// The `handle` must come from [`attach`] and not yet be cleaned up; the Java
/// side only calls with a non-zero handle.
unsafe fn layout_from_handle<'a>(handle: jlong) -> &'a dyn ViewGroupLayout {
    unsafe { &**(handle as *const Rc<dyn ViewGroupLayout>) }
}

extern "system" fn native_measure(
    _env: EnvUnowned,
    _class: JClass,
    handle: jlong,
    width_spec: jint,
    height_spec: jint,
) -> jlong {
    let (width, height) = unsafe { layout_from_handle(handle) }.measure(width_spec, height_spec);
    ((width as jlong) << 32) | (height as u32 as jlong)
}

extern "system" fn native_layout(
    _env: EnvUnowned,
    _class: JClass,
    handle: jlong,
    width: jint,
    height: jint,
) {
    unsafe { layout_from_handle(handle) }.layout(width, height);
}

extern "system" fn native_invalidate(_env: EnvUnowned, _class: JClass, handle: jlong) {
    unsafe { layout_from_handle(handle) }.invalidate();
}

/// `View.MeasureSpec`.
pub mod measure_spec {
    const MODE_MASK: i32 = 0b11 << 30;
    pub const UNSPECIFIED: i32 = 0;
    pub const EXACTLY: i32 = 1 << 30;
    pub const AT_MOST: i32 = 2 << 30;

    /// `MeasureSpec.makeMeasureSpec`; negative sizes clamp to zero.
    pub fn make(size: i32, mode: i32) -> i32 {
        (size.max(0) & !MODE_MASK) | mode
    }

    /// `MeasureSpec.getMode`
    pub fn mode(spec: i32) -> i32 {
        spec & MODE_MASK
    }

    /// `MeasureSpec.getSize`
    pub fn size(spec: i32) -> i32 {
        spec & !MODE_MASK
    }
}

/// Equivalent of `View.resolveSize`.
pub fn resolve_size(desired: i32, spec: i32) -> i32 {
    match measure_spec::mode(spec) {
        measure_spec::EXACTLY => measure_spec::size(spec),
        measure_spec::AT_MOST => desired.min(measure_spec::size(spec)),
        _ => desired,
    }
}

/// Calls `View.measure` on a child and returns its measured size in pixels.
pub fn measure_view(view: &JavaObject, width_spec: i32, height_spec: i32) -> (i32, i32) {
    with_env(|env| {
        assert!(!view.as_obj().is_null(), "cannot measure a null View");
        match env.as_cast::<View>(view.as_obj()) {
            Ok(view) => {
                let result = view.measure(env, width_spec, height_spec);
                check(env, result, "View.measure");
                let width = view.get_measured_width(env);
                let width = check(env, width, "View.getMeasuredWidth");
                let height = view.get_measured_height(env);
                (width, check(env, height, "View.getMeasuredHeight"))
            }
            Err(jni::errors::Error::WrongObjectType) => {
                // Native escape hatches can supply objects with compatible methods.
                view.call(
                    env,
                    "measure",
                    "(II)V",
                    &[JValue::Int(width_spec), JValue::Int(height_spec)],
                );
                let width = view
                    .call(env, "getMeasuredWidth", "()I", &[])
                    .i()
                    .expect("int return");
                let height = view
                    .call(env, "getMeasuredHeight", "()I", &[])
                    .i()
                    .expect("int return");
                (width, height)
            }
            Err(err) => check(env, Err(err), "cast to View"),
        }
    })
}

/// Calls `View.layout` on a child with edges relative to its parent.
pub fn layout_view(view: &JavaObject, left: i32, top: i32, right: i32, bottom: i32) {
    with_env(|env| {
        assert!(!view.as_obj().is_null(), "cannot lay out a null View");
        match env.as_cast::<View>(view.as_obj()) {
            Ok(view) => {
                let result = view.layout(env, left, top, right, bottom);
                check(env, result, "View.layout");
            }
            Err(jni::errors::Error::WrongObjectType) => {
                view.call(
                    env,
                    "layout",
                    "(IIII)V",
                    &[
                        JValue::Int(left),
                        JValue::Int(top),
                        JValue::Int(right),
                        JValue::Int(bottom),
                    ],
                );
            }
            Err(err) => check(env, Err(err), "cast to View"),
        }
    })
}

/// Calls `View.forceLayout` so the next measure/layout pass runs again.
pub fn force_layout_view(view: &JavaObject) {
    with_env(|env| {
        assert!(!view.as_obj().is_null(), "cannot forceLayout a null View");
        match env.as_cast::<View>(view.as_obj()) {
            Ok(view) => {
                let result = view.force_layout(env);
                check(env, result, "View.forceLayout");
            }
            Err(jni::errors::Error::WrongObjectType) => {
                view.call(env, "forceLayout", "()V", &[]);
            }
            Err(err) => check(env, Err(err), "cast to View"),
        }
    })
}

pub(super) fn request_layout(view: &JavaObject) {
    with_env(|env| {
        let view = check(env, env.as_cast::<View>(view.as_obj()), "cast to View");
        let result = view.request_layout(env);
        check(env, result, "View.requestLayout");
    });
}
