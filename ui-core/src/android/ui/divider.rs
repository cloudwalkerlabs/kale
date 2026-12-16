use crate::android::JavaObject;
use crate::android::java::{check, with_env};
use crate::widgets::{self, DividerOrientation, NativeDivider, NativeView};
use jni::objects::JValue;

#[derive(Clone)]
pub struct Separator(JavaObject);

pub type Divider = NativeDivider<JavaObject, Separator>;

impl widgets::Divider for Divider {
    fn new(orientation: DividerOrientation) -> Self {
        NativeDivider::from_view(
            NativeView::from_parts(
                |ctx| {
                    let view = super::new_view(ctx, "android/view/View");
                    let drawables = super::activity(ctx);
                    with_env(|env| {
                        let attr = env
                            .get_static_field(
                                jni::jni_str!("android/R$attr"),
                                jni::jni_str!("listDivider"),
                                jni::jni_sig!("I"),
                            )
                            .and_then(|attr| attr.i());
                        let attr = check(env, attr, "android.R.attr.listDivider");
                        let attrs = env.new_int_array(1);
                        let attrs = check(env, attrs, "divider attribute array");
                        check(
                            env,
                            attrs.set_region(env, 0, &[attr]),
                            "set divider attribute",
                        );
                        let typed = drawables
                            .call(
                                env,
                                "obtainStyledAttributes",
                                "([I)Landroid/content/res/TypedArray;",
                                &[JValue::Object(&attrs)],
                            )
                            .l()
                            .expect("typed array");
                        let drawable = env
                            .call_method(
                                &typed,
                                jni::jni_str!("getDrawable"),
                                jni::jni_sig!("(I)Landroid/graphics/drawable/Drawable;"),
                                &[JValue::Int(0)],
                            )
                            .and_then(|drawable| drawable.l());
                        let drawable = check(env, drawable, "read themed divider");
                        view.call_void(
                            "setBackground",
                            "(Landroid/graphics/drawable/Drawable;)V",
                            &[JValue::Object(&drawable)],
                        );
                        let recycled = env.call_method(
                            &typed,
                            jni::jni_str!("recycle"),
                            jni::jni_sig!("()V"),
                            &[],
                        );
                        check(env, recycled, "recycle divider attributes");
                        for object in [drawable, typed, attrs.into()] {
                            env.delete_local_ref(object);
                        }
                        Separator(view)
                    })
                },
                |divider| divider.0,
                |_, _| {},
                Default::default(),
                &super::VIEW_REGISTRY_KEY,
            ),
            orientation,
        )
    }
}
