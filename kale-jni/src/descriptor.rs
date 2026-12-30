use crate::{JniArg, JniArgs, JniReturn};
use jni::{
    Env, JValue,
    errors::{Error, Result},
    ids::{JFieldID, JMethodID, JStaticFieldID, JStaticMethodID},
    objects::{JClass, JObject},
    refs::{Auto, IntoAuto, LoaderContext, Weak},
    signature::{FieldSignature, JavaType, MethodSignature, Primitive},
    strings::JNIStr,
};
use std::{marker::PhantomData, sync::OnceLock};

/// A weak class reference and one cache slot per declared member.
pub struct ClassBinding<const N: usize> {
    class: Weak<JClass<'static>>,
    slots: [OnceLock<Resolved>; N],
}

/// A checked receiver borrowing its class binding and Java object.
#[derive(Clone, Copy)]
pub struct Receiver<'a, const N: usize> {
    binding: &'a ClassBinding<N>,
    object: &'a JObject<'a>,
}

impl<const N: usize> ClassBinding<N> {
    /// Wrap an already resolved class in a weak reference with `N` cache slots.
    pub fn from_class(env: &mut Env, class: &JClass) -> Result<Self> {
        Ok(Self {
            class: env.new_weak_ref(class)?,
            slots: std::array::from_fn(|_| OnceLock::new()),
        })
    }

    /// Resolve a binary class name, such as `java.lang.Math`, in this loader.
    /// The binding has room for `N` distinct descriptors.
    pub fn load(env: &mut Env, loader: &LoaderContext, name: &JNIStr) -> Result<Self> {
        let class = loader.load_class(env, name, false)?.auto();
        Self::from_class(env, &class)
    }

    /// Promote the weak class reference to a local reference for the current
    /// JNI frame. Returns [`Error::ObjectFreed`] once the class has been
    /// collected.
    pub fn class<'local>(&self, env: &mut Env<'local>) -> Result<Auto<'local, JClass<'local>>> {
        self.class
            .upgrade_local(env)?
            .map(IntoAuto::auto)
            .ok_or(Error::ObjectFreed)
    }

    /// Check whether `object` is a non-null instance of this binding's class.
    pub fn is_instance_of(&self, env: &mut Env, object: &JObject) -> Result<bool> {
        if object.is_null() {
            return Ok(false);
        }
        let class = self.class(env)?;
        env.is_instance_of(object, &*class)
    }

    /// Check the receiver once and borrow it for subsequent instance calls.
    pub fn bind<'a>(&'a self, env: &mut Env, object: &'a JObject<'a>) -> Result<Receiver<'a, N>> {
        if object.is_null() {
            return Err(Error::NullPtr("Java receiver"));
        }
        let class = self.class(env)?;
        if !env.is_instance_of(object, &*class)? {
            return Err(Error::WrongObjectType);
        }
        Ok(Receiver {
            binding: self,
            object,
        })
    }

    fn promote<'local>(&self, env: &mut Env<'local>) -> Result<Auto<'local, JClass<'local>>> {
        self.class(env)
    }
}

enum Id {
    Method(JMethodID),
    StaticMethod(JStaticMethodID),
    Field(JFieldID),
    StaticField(JStaticFieldID),
}

type Parameters = Box<[(usize, Weak<JClass<'static>>)]>;

struct Resolved {
    descriptor: &'static Member,
    id: Id,
    parameters: Parameters,
}

struct Member {
    slot: usize,
    name: &'static JNIStr,
}

impl Member {
    fn resolve<'a, const N: usize>(
        &'static self,
        binding: &'a ClassBinding<N>,
        lookup: impl FnOnce() -> Result<Resolved>,
    ) -> Result<&'a Resolved> {
        let slot = binding.slots.get(self.slot).ok_or(Error::WrongObjectType)?;
        let resolved = resolve(slot, lookup)?;
        // Handwritten descriptors must not accidentally reuse another member's ID.
        if !std::ptr::eq(resolved.descriptor, self) {
            return Err(Error::WrongObjectType);
        }
        Ok(resolved)
    }
}

// Lookup may run a class initializer that reenters Rust. Only publish a
// successful result and never hold the initialization lock across JNI.
fn resolve<T>(slot: &OnceLock<T>, lookup: impl FnOnce() -> Result<T>) -> Result<&T> {
    if let Some(value) = slot.get() {
        return Ok(value);
    }
    let value = lookup()?;
    Ok(slot.get_or_init(|| value))
}

impl Resolved {
    fn check(&self, env: &mut Env, args: &[JValue]) -> Result<()> {
        for (index, weak) in &self.parameters {
            let object = args[*index].l()?;
            if !object.is_null() {
                let expected = weak.upgrade_local(env)?.ok_or(Error::ObjectFreed)?.auto();
                if !env.is_instance_of(object, &*expected)? {
                    return Err(Error::WrongObjectType);
                }
            }
        }
        Ok(())
    }
}

fn type_matches(signature: JavaType, provided: JavaType) -> bool {
    signature == provided || (signature == JavaType::Array && provided == JavaType::Object)
}

fn next_descriptor(rest: &str) -> Option<(Option<&str>, &str)> {
    match *rest.as_bytes().first()? {
        b'B' | b'C' | b'D' | b'F' | b'I' | b'J' | b'S' | b'Z' => Some((None, &rest[1..])),
        b'L' => {
            let (name, tail) = rest[1..].split_once(';')?;
            (!name.is_empty()).then_some((Some(name), tail))
        }
        b'[' => {
            let dims = rest.bytes().take_while(|&b| b == b'[').count();
            let (_, tail) = next_descriptor(&rest[dims..])?;
            let array_desc = &rest[..rest.len() - tail.len()];
            Some((Some(array_desc), tail))
        }
        _ => None,
    }
}

fn object_parameter_names<'a>(
    signature: &'a str,
    types: &[JavaType],
) -> Result<Vec<(usize, &'a str)>> {
    let mut rest = signature.strip_prefix('(').unwrap_or(signature);
    let mut names = Vec::new();
    for (index, &ty) in types.iter().enumerate() {
        let (object_name, tail) = next_descriptor(rest).ok_or(Error::WrongObjectType)?;
        rest = tail;
        if matches!(ty, JavaType::Object | JavaType::Array) {
            let name = object_name.ok_or(Error::WrongObjectType)?;
            // Every non-null JNI object reference is an instance of java.lang.Object.
            if name != "java/lang/Object" {
                names.push((index, name));
            }
        }
    }
    Ok(names)
}

// Resolve reference and array parameters once through
// the declaring class's loader, including the bootstrap loader (null).
fn parameters(
    env: &mut Env,
    class: &JClass,
    signature: &JNIStr,
    types: &[JavaType],
) -> Result<Parameters> {
    if !types
        .iter()
        .any(|ty| matches!(ty, JavaType::Object | JavaType::Array))
    {
        return Ok(Box::default());
    }
    let sig = signature.to_str();
    let names = object_parameter_names(sig.as_ref(), types)?;
    if names.is_empty() {
        return Ok(Box::default());
    }
    let loader = class.get_class_loader(env)?.auto();
    let mut parameters = Vec::with_capacity(names.len());
    for (index, name) in names {
        let name = env.new_string(name.replace('/', "."))?.auto();
        let expected = JClass::for_name_with_loader(env, &*name, false, &*loader)?.auto();
        parameters.push((index, env.new_weak_ref(&*expected)?));
    }
    Ok(parameters.into_boxed_slice())
}

macro_rules! method {
    ($descriptor:ident, $receiver:ident: $receiver_type:ty, $binding:expr, $class:ident, $target:expr, $id:ident, $lookup:ident, $dispatch:ident) => {
        /// A static method description. Use a unique zero-based slot within
        /// the binding. The argument struct supplies the ordered JNI values
        /// and the return marker determines the Rust result type.
        pub struct $descriptor<A, R> {
            member: Member,
            signature: MethodSignature<'static, 'static>,
            types: PhantomData<fn(A) -> R>,
        }

        impl<A, R: JniReturn> $descriptor<A, R> {
            pub const fn new(
                slot: usize,
                name: &'static JNIStr,
                signature: MethodSignature<'static, 'static>,
            ) -> Self {
                Self {
                    member: Member { slot, name },
                    signature,
                    types: PhantomData,
                }
            }

            pub fn call<'local, const N: usize, const M: usize>(
                &'static self,
                env: &mut Env<'local>,
                $receiver: $receiver_type,
                args: A::Input<'_>,
            ) -> Result<R::Output<'local>>
            where
                A: JniArgs<M>,
            {
                let binding = $binding;
                let $class = binding.promote(env)?;
                let signature = &self.signature;
                let values = A::into_values(args);
                if !type_matches(signature.ret(), R::TYPE)
                    || signature.args().len() != values.len()
                    || !signature
                        .args()
                        .iter()
                        .copied()
                        .zip(values.iter().map(JValue::java_type))
                        .all(|(expected, actual)| type_matches(expected, actual))
                {
                    return Err(Error::WrongObjectType);
                }
                let resolved = self.member.resolve(binding, || {
                    let id = env.$lookup(&*$class, self.member.name, signature)?;
                    let parameters = parameters(env, &$class, signature.sig(), signature.args())?;
                    Ok(Resolved {
                        descriptor: &self.member,
                        id: Id::$id(id),
                        parameters,
                    })
                })?;
                let Id::$id(id) = resolved.id else {
                    return Err(Error::WrongObjectType);
                };
                resolved.check(env, &values)?;
                let packed = values.map(|value| value.as_jni());
                // The ID was resolved for this live class and signature. The
                // argument count, primitive types and all object types
                // were checked before dispatch.
                let value = unsafe { env.$dispatch($target, id, R::TYPE, &packed)? };
                R::convert(env, value)
            }
        }
    };
}

method!(
    JavaMethodDescriptor, receiver: &Receiver<'_, N>, receiver.binding, class, receiver.object,
    Method, get_method_id, call_method_unchecked
);
method!(
    JavaStaticMethodDescriptor, binding: &ClassBinding<N>, binding, class, &*class,
    StaticMethod, get_static_method_id, call_static_method_unchecked
);

/// A static constructor description with a unique zero-based slot in its
/// binding.
pub struct JavaConstructorDescriptor<A> {
    member: Member,
    signature: MethodSignature<'static, 'static>,
    args: PhantomData<fn(A)>,
}

impl<A> JavaConstructorDescriptor<A> {
    pub const fn new(slot: usize, signature: MethodSignature<'static, 'static>) -> Self {
        Self {
            member: Member {
                slot,
                name: jni::jni_str!("<init>"),
            },
            signature,
            args: PhantomData,
        }
    }

    pub fn call<'local, const N: usize, const M: usize>(
        &'static self,
        env: &mut Env<'local>,
        binding: &ClassBinding<N>,
        args: A::Input<'_>,
    ) -> Result<JObject<'local>>
    where
        A: JniArgs<M>,
    {
        let class = binding.promote(env)?;
        let signature = &self.signature;
        let values = A::into_values(args);
        if signature.ret() != JavaType::Primitive(Primitive::Void)
            || signature.args().len() != values.len()
            || !signature
                .args()
                .iter()
                .copied()
                .zip(values.iter().map(JValue::java_type))
                .all(|(expected, actual)| type_matches(expected, actual))
        {
            return Err(Error::WrongObjectType);
        }
        let resolved = self.member.resolve(binding, || {
            let id = env.get_method_id(&*class, self.member.name, signature)?;
            let parameters = parameters(env, &class, signature.sig(), signature.args())?;
            Ok(Resolved {
                descriptor: &self.member,
                id: Id::Method(id),
                parameters,
            })
        })?;
        let Id::Method(id) = resolved.id else {
            return Err(Error::WrongObjectType);
        };
        resolved.check(env, &values)?;
        let packed = values.map(|value| value.as_jni());
        // The constructor ID was resolved for this live class and signature.
        // The argument count, primitive types and all reference/array classes
        // were checked before dispatch.
        unsafe { env.new_object_unchecked(&*class, id, &packed) }
    }
}

macro_rules! field {
    ($descriptor:ident, $receiver:ident: $receiver_type:ty, $binding:expr, $class:ident, $target:expr, $id:ident, $lookup:ident, $get:ident, $set:ident) => {
        /// A field description with a unique zero-based slot in its binding.
        pub struct $descriptor<T> {
            member: Member,
            signature: FieldSignature<'static>,
            ty: PhantomData<fn() -> T>,
        }

        impl<T: JniArg> $descriptor<T> {
            pub const fn new(
                slot: usize,
                name: &'static JNIStr,
                signature: FieldSignature<'static>,
            ) -> Self {
                Self {
                    member: Member { slot, name },
                    signature,
                    ty: PhantomData,
                }
            }

            fn resolve<'a, const N: usize>(
                &'static self,
                env: &mut Env,
                binding: &'a ClassBinding<N>,
                class: &JClass,
            ) -> Result<&'a Resolved> {
                if !type_matches(self.signature.ty(), T::TYPE) {
                    return Err(Error::WrongObjectType);
                }
                self.member.resolve(binding, || {
                    let id = env.$lookup(class, self.member.name, &self.signature)?;
                    let parameters =
                        parameters(env, class, self.signature.sig(), &[self.signature.ty()])?;
                    Ok(Resolved {
                        descriptor: &self.member,
                        id: Id::$id(id),
                        parameters,
                    })
                })
            }

            pub fn get<'local, const N: usize>(
                &'static self,
                env: &mut Env<'local>,
                $receiver: $receiver_type,
            ) -> Result<T::Output<'local>> {
                let binding = $binding;
                let $class = binding.promote(env)?;
                let resolved = self.resolve(env, binding, &$class)?;
                let Id::$id(id) = resolved.id else {
                    return Err(Error::WrongObjectType);
                };
                // The field ID and type were resolved together for this live class.
                let value = unsafe { env.$get($target, id, T::TYPE)? };
                T::convert(env, value)
            }

            pub fn set<const N: usize>(
                &'static self,
                env: &mut Env,
                $receiver: $receiver_type,
                value: T::Input<'_>,
            ) -> Result<()> {
                let binding = $binding;
                let $class = binding.promote(env)?;
                let resolved = self.resolve(env, binding, &$class)?;
                let Id::$id(id) = resolved.id else {
                    return Err(Error::WrongObjectType);
                };
                let value = T::value(&value);
                resolved.check(env, &[value])?;
                // The field type matches the sealed argument type, including
                // the checked reference class for non-null object values.
                unsafe { env.$set($target, id, value) }
            }
        }
    };
}

field!(
    JavaFieldDescriptor, receiver: &Receiver<'_, N>, receiver.binding, class, receiver.object,
    Field, get_field_id, get_field_unchecked, set_field_unchecked
);
field!(
    JavaStaticFieldDescriptor, binding: &ClassBinding<N>, binding, class, &*class,
    StaticField, get_static_field_id, get_static_field_unchecked, set_static_field_unchecked
);

#[cfg(test)]
mod tests {
    use super::*;
    use jni::signature::Primitive;

    #[test]
    fn failed_lookup_can_retry_and_reenter() {
        let slot = OnceLock::new();
        assert!(resolve(&slot, || Err(Error::ObjectFreed)).is_err());
        let id = resolve(&slot, || {
            resolve(&slot, || Ok(7))?;
            Ok(7)
        })
        .unwrap();
        assert_eq!(*id, 7);
        assert_eq!(*resolve(&slot, || unreachable!()).unwrap(), 7);
    }

    #[test]
    fn parses_object_and_array_parameter_names_and_skips_java_object() {
        let names = object_parameter_names(
            "(I[Ljava/lang/String;Ljava/lang/Object;[[ILjava/lang/Integer;)Ljava/lang/Double;",
            &[
                JavaType::Primitive(Primitive::Int),
                JavaType::Array,
                JavaType::Object,
                JavaType::Array,
                JavaType::Object,
            ],
        )
        .unwrap();
        assert_eq!(
            names,
            vec![
                (1, "[Ljava/lang/String;"),
                (3, "[[I"),
                (4, "java/lang/Integer"),
            ]
        );

        let field = object_parameter_names("Ljava/lang/String;", &[JavaType::Object]).unwrap();
        assert_eq!(field, vec![(0, "java/lang/String")]);

        let array_field = object_parameter_names("[I", &[JavaType::Array]).unwrap();
        assert_eq!(array_field, vec![(0, "[I")]);

        let object_field =
            object_parameter_names("Ljava/lang/Object;", &[JavaType::Object]).unwrap();
        assert!(object_field.is_empty());

        assert!(object_parameter_names("I", &[JavaType::Object]).is_err());
        assert!(object_parameter_names("L;", &[JavaType::Object]).is_err());
    }
}
