use super::ImageView;
use crate::Prop;
use crate::android::{ACTIVITY, JavaObject, java};
use crate::widgets::{self, COLOR_SCHEME, Color, ContentFit, ImageCodec, NativeView, VectorAsset};
use jni::objects::{JObject, JValue};
use reactive_core::{Signal, SignalExt};
use std::error::Error;

pub type Image = NativeView<JavaObject, ImageView>;

/// A native `android.graphics.drawable.Drawable` (such as a `BitmapDrawable`
/// from [`BitmapCodec`] or a `VectorDrawable`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Drawable(pub JavaObject);

pub static PROP_IMAGE: Prop<Image, ImageView, Drawable> = Prop::new(|view, drawable| {
    view.call_void(
        "setImageDrawable",
        "(Landroid/graphics/drawable/Drawable;)V",
        &[JValue::Object(drawable.0.as_obj())],
    )
});

pub static PROP_CONTENT_DESCRIPTION: Prop<Image, ImageView, Option<String>> =
    Prop::new(|view, desc| match desc {
        Some(desc) => view.set_text("setContentDescription", &desc),
        None => view.call_void(
            "setContentDescription",
            "(Ljava/lang/CharSequence;)V",
            &[JValue::Object(&JObject::null())],
        ),
    });

static PROP_FIT: Prop<Image, ImageView, ContentFit> = Prop::new(|view, fit| {
    java::with_env(|env| {
        let name = match fit {
            ContentFit::Contain => "FIT_CENTER",
            ContentFit::Cover => "CENTER_CROP",
            ContentFit::Fill => "FIT_XY",
        };
        let scale = env
            .get_static_field(
                jni::jni_str!("android/widget/ImageView$ScaleType"),
                jni::strings::JNIString::new(name),
                jni::jni_sig!("Landroid/widget/ImageView$ScaleType;"),
            )
            .and_then(|value| value.l());
        let scale = java::check(env, scale, "image scale type");
        view.call_void(
            "setScaleType",
            "(Landroid/widget/ImageView$ScaleType;)V",
            &[JValue::Object(&scale)],
        );
        env.delete_local_ref(scale);
    })
});

pub(super) fn load_vector_drawable(activity: &JavaObject, asset_name: &str) -> Option<JavaObject> {
    jni::JavaVM::singleton().expect("JavaVM initialised").with_local_frame(12, |env| -> jni::errors::Result<Option<JavaObject>> {
        let resources = env
            .call_method(
                activity.as_obj(),
                jni::jni_str!("getResources"),
                jni::jni_sig!("()Landroid/content/res/Resources;"),
                &[],
            )?
            .l()?;
        let pkg = env
            .call_method(
                activity.as_obj(),
                jni::jni_str!("getPackageName"),
                jni::jni_sig!("()Ljava/lang/String;"),
                &[],
            )?
            .l()?;
        let j_name = env.new_string(asset_name)?;
        let j_type = env.new_string("drawable")?;
        let res_id = env
            .call_method(
                &resources,
                jni::jni_str!("getIdentifier"),
                jni::jni_sig!("(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)I"),
                &[
                    JValue::Object(&j_name),
                    JValue::Object(&j_type),
                    JValue::Object(&pkg),
                ],
            )?
            .i()?;
        if res_id == 0 {
            return Ok(None);
        }
        let theme = env
            .call_method(
                activity.as_obj(),
                jni::jni_str!("getTheme"),
                jni::jni_sig!("()Landroid/content/res/Resources$Theme;"),
                &[],
            )?
            .l()?;
        let drawable = env
            .call_method(
                &resources,
                jni::jni_str!("getDrawable"),
                jni::jni_sig!("(ILandroid/content/res/Resources$Theme;)Landroid/graphics/drawable/Drawable;"),
                &[JValue::Int(res_id), JValue::Object(&theme)],
            )?
            .l()?;
        if drawable.is_null() {
            Ok(None)
        } else {
            Ok(Some(JavaObject::new(env, &drawable)))
        }
    })
    .unwrap_or(None)
}

fn apply_vector_drawable(view: &ImageView, activity: &JavaObject, asset_name: &str) {
    let _ = jni::JavaVM::singleton().expect("JavaVM initialised").with_local_frame(12, |env| -> jni::errors::Result<()> {
        let resources = env
            .call_method(
                activity.as_obj(),
                jni::jni_str!("getResources"),
                jni::jni_sig!("()Landroid/content/res/Resources;"),
                &[],
            )?
            .l()?;
        let pkg = env
            .call_method(
                activity.as_obj(),
                jni::jni_str!("getPackageName"),
                jni::jni_sig!("()Ljava/lang/String;"),
                &[],
            )?
            .l()?;
        let j_name = env.new_string(asset_name)?;
        let j_type = env.new_string("drawable")?;
        let res_id = env
            .call_method(
                &resources,
                jni::jni_str!("getIdentifier"),
                jni::jni_sig!("(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)I"),
                &[
                    JValue::Object(&j_name),
                    JValue::Object(&j_type),
                    JValue::Object(&pkg),
                ],
            )?
            .i()?;
        if res_id != 0 {
            let theme = env
                .call_method(
                    activity.as_obj(),
                    jni::jni_str!("getTheme"),
                    jni::jni_sig!("()Landroid/content/res/Resources$Theme;"),
                    &[],
                )?
                .l()?;
            let drawable = env
                .call_method(
                    &resources,
                    jni::jni_str!("getDrawable"),
                    jni::jni_sig!("(ILandroid/content/res/Resources$Theme;)Landroid/graphics/drawable/Drawable;"),
                    &[JValue::Int(res_id), JValue::Object(&theme)],
                )?
                .l()?;
            if !drawable.is_null() {
                let _ = env.call_method(
                    view.0.as_obj(),
                    jni::jni_str!("setImageDrawable"),
                    jni::jni_sig!("(Landroid/graphics/drawable/Drawable;)V"),
                    &[JValue::Object(&drawable)],
                )?;
                let _ = env.call_method(view.0.as_obj(), jni::jni_str!("requestLayout"), jni::jni_sig!("()V"), &[])?;
            }
        } else {
            let _ = env.call_method(
                view.0.as_obj(),
                jni::jni_str!("setImageDrawable"),
                jni::jni_sig!("(Landroid/graphics/drawable/Drawable;)V"),
                &[JValue::Object(&JObject::null())],
            )?;
        }
        Ok(())
    });
}

fn apply_tint(view: &ImageView, color: Option<Color>) {
    let _ = jni::JavaVM::singleton()
        .expect("JavaVM initialised")
        .with_local_frame(8, |env| -> jni::errors::Result<()> {
            match color {
                Some(color) => {
                    let argb = super::label::native_color(&view.0, color) as i32;
                    let csl = env
                        .call_static_method(
                            jni::jni_str!("android/content/res/ColorStateList"),
                            jni::jni_str!("valueOf"),
                            jni::jni_sig!("(I)Landroid/content/res/ColorStateList;"),
                            &[JValue::Int(argb)],
                        )?
                        .l()?;
                    let _ = env.call_method(
                        view.0.as_obj(),
                        jni::jni_str!("setImageTintList"),
                        jni::jni_sig!("(Landroid/content/res/ColorStateList;)V"),
                        &[JValue::Object(&csl)],
                    )?;
                }
                None => {
                    let _ = env.call_method(
                        view.0.as_obj(),
                        jni::jni_str!("setImageTintList"),
                        jni::jni_sig!("(Landroid/content/res/ColorStateList;)V"),
                        &[JValue::Object(&JObject::null())],
                    )?;
                }
            }
            Ok(())
        });
}

impl widgets::Image for Image {
    type NativeHandle = Drawable;

    fn vector<S: Into<String>>(
        asset: impl Signal<Value = VectorAsset> + 'static,
        desc: Option<impl Signal<Value = S> + 'static>,
    ) -> Self {
        NativeView::from_parts(
            |ctx| {
                let view = ImageView(super::new_view(ctx, "android/widget/ImageView"));
                view.call_void("setAdjustViewBounds", "(Z)V", &[JValue::Bool(true)]);
                view
            },
            Into::into,
            |_, _| {},
            Default::default(),
            &super::VIEW_REGISTRY_KEY,
        )
        .bind_setup(move |view, ctx| {
            let activity = ctx.use_context(&ACTIVITY);
            let color_scheme = ctx.use_context(&COLOR_SCHEME);
            ctx.create_effect(move |_, _| {
                let asset = asset.read();
                if let Some(scheme) = color_scheme.as_ref() {
                    let _ = scheme.read();
                }
                if let Some(activity) = activity.as_ref() {
                    let activity = activity.read();
                    apply_vector_drawable(&view, &activity, asset.name);
                }
            });
        })
        .bind(
            PROP_CONTENT_DESCRIPTION,
            desc.map_value(|d| d.map(Into::into)),
        )
    }

    fn content_fit(self, fit: impl Signal<Value = ContentFit> + 'static) -> Self {
        self.bind(PROP_FIT, fit)
    }

    fn tint(self, color: impl Signal<Value = Option<Color>> + 'static) -> Self {
        self.bind_setup(move |view, ctx| {
            let color_scheme = ctx.use_context(&COLOR_SCHEME);
            ctx.create_effect(move |_, _| {
                if let Some(scheme) = color_scheme.as_ref() {
                    let _ = scheme.read();
                }
                apply_tint(&view, color.read());
            });
        })
    }

    fn new<S: Into<String>>(
        image: impl Signal<Value = Drawable> + 'static,
        desc: Option<impl Signal<Value = S> + 'static>,
    ) -> Self {
        NativeView::from_parts(
            |ctx| {
                let view = ImageView(super::new_view(ctx, "android/widget/ImageView"));
                // Keep the measured size in the drawable's aspect ratio when
                // only one dimension is constrained.
                view.call_void("setAdjustViewBounds", "(Z)V", &[JValue::Bool(true)]);
                view
            },
            Into::into,
            |_, _| {},
            Default::default(),
            &super::VIEW_REGISTRY_KEY,
        )
        .bind(PROP_IMAGE, image)
        .bind(
            PROP_CONTENT_DESCRIPTION,
            desc.map_value(|d| d.map(Into::into)),
        )
    }
}

/// Decodes raster images with `BitmapFactory` and wraps them in a
/// `BitmapDrawable`. Safe to call from any thread.
pub struct BitmapCodec;

impl BitmapCodec {
    fn decode(data: &[u8]) -> Result<Drawable, Box<dyn Error + Send + Sync>> {
        jni::JavaVM::singleton()?.attach_current_thread(|env| {
            let bytes = env.byte_array_from_slice(data)?;
            let bitmap = env
                .call_static_method(
                    jni::jni_str!("android/graphics/BitmapFactory"),
                    jni::jni_str!("decodeByteArray"),
                    jni::jni_sig!("([BII)Landroid/graphics/Bitmap;"),
                    &[
                        JValue::Object(&bytes),
                        JValue::Int(0),
                        JValue::Int(data.len() as i32),
                    ],
                )
                .and_then(|v| v.l());

            let bitmap = match bitmap {
                Ok(bitmap) if !bitmap.is_null() => bitmap,
                Ok(_) => return Err("BitmapFactory could not decode the image".into()),
                Err(err) => {
                    let _ = env.exception_clear();
                    return Err(err.into());
                }
            };

            let resources = env
                .call_static_method(
                    jni::jni_str!("android/content/res/Resources"),
                    jni::jni_str!("getSystem"),
                    jni::jni_sig!("()Landroid/content/res/Resources;"),
                    &[],
                )
                .and_then(|v| v.l());
            let resources = match resources {
                Ok(res) => res,
                Err(err) => {
                    let _ = env.exception_clear();
                    return Err(err.into());
                }
            };

            let drawable = env.new_object(
                jni::jni_str!("android/graphics/drawable/BitmapDrawable"),
                jni::jni_sig!("(Landroid/content/res/Resources;Landroid/graphics/Bitmap;)V"),
                &[JValue::Object(&resources), JValue::Object(&bitmap)],
            );
            match drawable {
                Ok(drawable) if !drawable.is_null() => {
                    Ok(Drawable(JavaObject::new(env, &drawable)))
                }
                Ok(_) => Err("failed to construct BitmapDrawable".into()),
                Err(err) => {
                    let _ = env.exception_clear();
                    Err(err.into())
                }
            }
        })
    }
}

impl ImageCodec for BitmapCodec {
    type NativeHandle = Drawable;

    fn decode_static(data: &'static [u8]) -> Result<Drawable, Box<dyn Error + Send + Sync>> {
        Self::decode(data)
    }

    fn decode_owned(data: Vec<u8>) -> Result<Drawable, Box<dyn Error + Send + Sync>> {
        Self::decode(&data)
    }
}
