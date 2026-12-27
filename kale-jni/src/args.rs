use jni::{
    Env, JValue, JValueOwned,
    errors::Result,
    objects::{JObject, JString},
    signature::{JavaType, Primitive},
};

mod sealed {
    pub trait Sealed {}
}

/// A Java value usable as a method parameter or field value.
/// Reference types use the static JNI type as a marker and borrow the actual
/// object only for the duration of the call.
pub trait JniArg: JniReturn {
    type Input<'a>;
    #[doc(hidden)]
    fn value<'a>(input: &Self::Input<'a>) -> JValue<'a>;
}

/// The result of a Java method or field read, tied to the current JNI frame.
pub trait JniReturn: sealed::Sealed {
    type Output<'local>;
    #[doc(hidden)]
    const TYPE: JavaType;
    #[doc(hidden)]
    fn convert<'local>(
        env: &Env<'local>,
        value: JValueOwned<'local>,
    ) -> Result<Self::Output<'local>>;
}

macro_rules! primitive {
    ($($ty:ty => $kind:ident, $read:ident);* $(;)?) => {$(
        impl sealed::Sealed for $ty {}
        impl JniArg for $ty {
            type Input<'a> = Self;
            fn value<'a>(input: &Self) -> JValue<'a> {
                JValue::$kind(*input)
            }
        }
        impl JniReturn for $ty {
            type Output<'local> = Self;
            const TYPE: JavaType = JavaType::Primitive(Primitive::$kind);
            fn convert<'local>(_: &Env<'local>, value: JValueOwned<'local>) -> Result<Self> {
                value.$read()
            }
        }
    )*};
}

primitive! {
    i8 => Byte, b;
    u16 => Char, c;
    i16 => Short, s;
    i32 => Int, i;
    i64 => Long, j;
    f32 => Float, f;
    f64 => Double, d;
}

impl sealed::Sealed for bool {}
impl JniArg for bool {
    type Input<'a> = bool;
    fn value<'a>(input: &bool) -> JValue<'a> {
        JValue::Bool(*input)
    }
}
impl JniReturn for bool {
    type Output<'local> = bool;
    const TYPE: JavaType = JavaType::Primitive(Primitive::Boolean);
    fn convert<'local>(_: &Env<'local>, value: JValueOwned<'local>) -> Result<bool> {
        value.z()
    }
}

impl sealed::Sealed for () {}
impl JniReturn for () {
    type Output<'local> = ();
    const TYPE: JavaType = JavaType::Primitive(Primitive::Void);
    fn convert<'local>(_: &Env<'local>, value: JValueOwned<'local>) -> Result<()> {
        value.v()
    }
}

impl sealed::Sealed for JObject<'static> {}
impl JniArg for JObject<'static> {
    type Input<'a> = &'a JObject<'a>;
    fn value<'a>(input: &Self::Input<'a>) -> JValue<'a> {
        JValue::Object(input)
    }
}
impl JniReturn for JObject<'static> {
    type Output<'local> = Option<JObject<'local>>;
    const TYPE: JavaType = JavaType::Object;
    fn convert<'local>(
        _: &Env<'local>,
        value: JValueOwned<'local>,
    ) -> Result<Self::Output<'local>> {
        let object = value.l()?;
        Ok((!object.is_null()).then_some(object))
    }
}

impl sealed::Sealed for JString<'static> {}
impl JniArg for JString<'static> {
    type Input<'a> = &'a JString<'a>;
    fn value<'a>(input: &Self::Input<'a>) -> JValue<'a> {
        JValue::from(*input)
    }
}
impl JniReturn for JString<'static> {
    type Output<'local> = Option<JString<'local>>;
    const TYPE: JavaType = JavaType::Object;
    fn convert<'local>(
        env: &Env<'local>,
        value: JValueOwned<'local>,
    ) -> Result<Self::Output<'local>> {
        let Some(object) = JObject::convert(env, value)? else {
            return Ok(None);
        };
        env.cast_local::<JString>(object).map(Some)
    }
}

/// Convert named arguments into a fixed-size array in Java declaration order.
/// The input lifetime is independent of the return frame. Implementations
/// supply safe JNI values, which the descriptor validates before dispatch.
pub trait JniArgs<const N: usize> {
    type Input<'a>;
    fn into_values<'a>(args: Self::Input<'a>) -> [JValue<'a>; N];
}

impl JniArgs<0> for () {
    type Input<'a> = ();
    fn into_values<'a>(_: ()) -> [JValue<'a>; 0] {
        []
    }
}
