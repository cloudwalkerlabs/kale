use crate::{JniArg, JniArgs, JniReturn};
use jni::{
    Env, JValue,
    errors::{Error, Result},
    ids::{JFieldID, JMethodID, JStaticFieldID, JStaticMethodID},
    objects::{JClass, JObject},
    refs::{Auto, IntoAuto, LoaderContext, Weak},
    signature::{FieldSignature, JavaType, MethodSignature},
    strings::JNIStr,
};
use std::{marker::PhantomData, sync::OnceLock};

/// A weak class reference and one cache slot per declared member.
pub struct ClassBinding<const N: usize> {
    class: Weak<JClass<'static>>,
    slots: [OnceLock<Resolved>; N],
}

/// A checked receiver borrowing its class binding and Java object.
pub struct Receiver<'a, const N: usize> {
    binding: &'a ClassBinding<N>,
    object: &'a JObject<'a>,
}

impl<const N: usize> ClassBinding<N> {
    /// Resolve a binary class name, such as `java.lang.Math`, in this loader.
    /// The binding has room for `N` distinct descriptors.
    pub fn load(env: &mut Env, loader: &LoaderContext, name: &JNIStr) -> Result<Self> {
        let class = loader.load_class(env, name, false)?.auto();
        Ok(Self {
            class: env.new_weak_ref(&*class)?,
            slots: std::array::from_fn(|_| OnceLock::new()),
        })
    }

    /// Check the receiver once and borrow it for subsequent instance calls.
    pub fn bind<'a>(&'a self, env: &mut Env, object: &'a JObject<'a>) -> Result<Receiver<'a, N>> {
        if object.is_null() {
            return Err(Error::NullPtr("Java receiver"));
        }
        let class = self.promote(env)?;
        if !env.is_instance_of(object, &*class)? {
            return Err(Error::WrongObjectType);
        }
        Ok(Receiver {
            binding: self,
            object,
        })
    }

    fn promote<'local>(&self, env: &mut Env<'local>) -> Result<Auto<'local, JClass<'local>>> {
        self.class
            .upgrade_local(env)?
            .map(IntoAuto::auto)
            .ok_or(Error::ObjectFreed)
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

// Resolve reference parameters once through
// the declaring class's loader, including the bootstrap loader (null).
fn parameters(
    env: &mut Env,
    class: &JClass,
    signature: &JNIStr,
    types: &[JavaType],
) -> Result<Parameters> {
    if !types.contains(&JavaType::Object) {
        return Ok(Box::default());
    }
    let loader = class.get_class_loader(env)?.auto();
    let mut parameters = Vec::new();
    let names = signature.to_str();
    let mut rest = names.as_ref();
    for (index, &ty) in types.iter().enumerate() {
        if ty != JavaType::Object {
            continue;
        }
        let (_, tail) = rest.split_once('L').ok_or(Error::WrongObjectType)?;
        let (name, tail) = tail.split_once(';').ok_or(Error::WrongObjectType)?;
        rest = tail;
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
                if signature.ret() != R::TYPE
                    || !signature
                        .args()
                        .iter()
                        .copied()
                        .eq(values.iter().map(JValue::java_type))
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
                    unreachable!()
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
                self.member.resolve(binding, || {
                    if self.signature.ty() != T::TYPE {
                        return Err(Error::WrongObjectType);
                    }
                    let id = env.$lookup(class, self.member.name, &self.signature)?;
                    let parameters = parameters(env, class, self.signature.sig(), &[T::TYPE])?;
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
                    unreachable!()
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
                    unreachable!()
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
}
