//! Custom layouts backed by `io.cloudwalkerlabs.kale.KaleLayout`, a `ViewGroup`
//! whose `onMeasure`/`onLayout` call into a Rust [`ViewGroupLayout`].
//!
//! The Java class knows nothing about any layout algorithm. A container
//! creates the view with [`new_layout_view`], adds its children with
//! `addView`, and [`attach`]es an object that measures and places them.
//! [`Flex`](super::flex::Flex) is one such layout.

use crate::android::JavaObject;
use crate::android::bindings::{KaleLayout, View};
use crate::android::java::{self, check, checked, with_env, with_env_checked};
use jni::errors::Error;
use jni::objects::{JClass, JValue};
use jni::refs::{IntoAuto, Reference};
use jni::sys::{jint, jlong};
use jni::{Env, EnvUnowned};
use kale_core::SetupContext;
use std::any::Any;
use std::ffi::c_void;
use std::rc::Rc;
use std::sync::Arc;

const NATIVES: &[(&str, &str, *mut c_void)] = &[
    ("nativeMeasure", "(JII)J", native_measure as *mut c_void),
    ("nativeLayout", "(JII)V", native_layout as *mut c_void),
    ("nativeInvalidate", "(J)V", native_invalidate as *mut c_void),
];

fn kale_layout(env: &mut Env) -> jni::errors::Result<Arc<KaleLayout>> {
    java::app_binding_with_natives::<KaleLayout>(env, NATIVES)
}

fn view_binding(env: &mut Env) -> jni::errors::Result<Arc<View>> {
    java::system_binding::<View>(env)
}

/// Measure and layout passes of a `KaleLayout`, all values in pixels.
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

/// Creates a `KaleLayout` with no layout attached yet. Until one is
/// attached it measures as small as its specs allow and places nothing.
pub fn new_layout_view(ctx: &SetupContext) -> JavaObject {
    let activity = super::activity(ctx);
    with_env_checked("KaleLayout.<init>", |env| {
        let binding = kale_layout(env)?;
        let obj = binding.new(env, activity.as_obj())?.auto();
        Ok(JavaObject::new(env, &obj))
    })
}

fn set_native_handle(view: &JavaObject, handle: jlong) {
    with_env_checked("KaleLayout.nativeHandle", |env| {
        let binding = kale_layout(env)?;
        binding
            .bind(env, view.as_obj())?
            .set_nativeHandle(env, handle)
    });
}

/// Makes `layout` drive the measure and layout passes of `view`, a view from
/// [`new_layout_view`], until the component of `ctx` is disposed.
pub fn attach(ctx: &SetupContext, view: &JavaObject, layout: Rc<dyn ViewGroupLayout>) {
    // A thin pointer to the fat `Rc<dyn _>` fits the Java `long` field.
    let handle = Box::into_raw(Box::new(layout));
    set_native_handle(view, handle as jlong);
    ctx.on_cleanup({
        let view = view.clone();
        move || {
            set_native_handle(&view, 0);
            drop(unsafe { Box::from_raw(handle) });
        }
    });
}

/// The layout [`attach`]ed to `view`, if `view` is a `KaleLayout` with one.
pub fn attached_layout(view: &JavaObject) -> Option<Rc<dyn ViewGroupLayout>> {
    with_env_checked("KaleLayout.attached_layout", |env| {
        let binding = kale_layout(env)?;
        match binding.bind(env, view.as_obj()) {
            Ok(receiver) => match receiver.get_nativeHandle(env)? {
                0 => Ok(None),
                // Non-zero, so attached and not yet cleaned up.
                handle => Ok(Some(
                    unsafe { &*(handle as *const Rc<dyn ViewGroupLayout>) }.clone(),
                )),
            },
            Err(Error::WrongObjectType) => Ok(None),
            Err(err) => Err(err),
        }
    })
}

pub(crate) fn register_natives(env: &mut Env) {
    let _ = checked(env, "KaleLayout", kale_layout);
}

/// The `handle` must come from [`attach`] and not yet be cleaned up; the Java
/// side only calls with a non-zero handle.
unsafe fn layout_from_handle<'a>(handle: jlong) -> &'a dyn ViewGroupLayout {
    unsafe { &**(handle as *const Rc<dyn ViewGroupLayout>) }
}

extern "system" fn native_measure(
    _env: EnvUnowned,
    class: JClass,
    handle: jlong,
    width_spec: jint,
    height_spec: jint,
) -> jlong {
    let _guard = java::callback_loader(&class);
    let (width, height) = unsafe { layout_from_handle(handle) }.measure(width_spec, height_spec);
    ((width as jlong) << 32) | (height as u32 as jlong)
}

extern "system" fn native_layout(
    _env: EnvUnowned,
    class: JClass,
    handle: jlong,
    width: jint,
    height: jint,
) {
    let _guard = java::callback_loader(&class);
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
        let binding = checked(env, "android.view.View", view_binding);
        match binding.bind(env, view.as_obj()) {
            Ok(view) => checked(env, "View.measure", |env| {
                view.measure(env, width_spec, height_spec)?;
                let width = view.getMeasuredWidth(env)?;
                let height = view.getMeasuredHeight(env)?;
                Ok((width, height))
            }),
            Err(Error::WrongObjectType) => {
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
            Err(err) => check(env, Err(err), "bind View"),
        }
    })
}

/// Calls `View.layout` on a child with edges relative to its parent.
pub fn layout_view(view: &JavaObject, left: i32, top: i32, right: i32, bottom: i32) {
    with_env(|env| {
        assert!(!view.as_obj().is_null(), "cannot lay out a null View");
        let binding = checked(env, "android.view.View", view_binding);
        match binding.bind(env, view.as_obj()) {
            Ok(view) => checked(env, "View.layout", |env| {
                view.layout(env, left, top, right, bottom)
            }),
            Err(Error::WrongObjectType) => {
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
            Err(err) => check(env, Err(err), "bind View"),
        }
    })
}

/// Calls `View.forceLayout` so the next measure/layout pass runs again.
pub fn force_layout_view(view: &JavaObject) {
    with_env(|env| {
        assert!(!view.as_obj().is_null(), "cannot forceLayout a null View");
        let binding = checked(env, "android.view.View", view_binding);
        match binding.bind(env, view.as_obj()) {
            Ok(view) => checked(env, "View.forceLayout", |env| view.forceLayout(env)),
            Err(Error::WrongObjectType) => {
                view.call(env, "forceLayout", "()V", &[]);
            }
            Err(err) => check(env, Err(err), "bind View"),
        }
    })
}

pub(super) fn request_layout(view: &JavaObject) {
    with_env_checked("View.requestLayout", |env| {
        let binding = view_binding(env)?;
        binding.bind(env, view.as_obj())?.requestLayout(env)
    });
}
