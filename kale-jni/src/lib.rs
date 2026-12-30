//! Typed Java access with a weak class reference and cached member IDs.
//!
//! Declare the members you use, then load a binding once per host. The binding
//! can be shared between threads. Each operation takes the calling thread's
//! [`jni::Env`]. A collected class yields [`jni::errors::Error::ObjectFreed`]
//! and the host can load a fresh binding.
//!
//! ```no_run
//! use kale_jni::{declare_java_access, jni};
//! use jni::{Env, errors::Result, objects::JObject, refs::LoaderContext};
//!
//! declare_java_access! {
//!     class my.example.ClassName {
//!         public static void funcA(String a, int b);
//!         public String funcC(my.example.OtherClass c);
//!         public double my_field;
//!     }
//! }
//!
//! fn load(env: &mut Env, loader: &LoaderContext) -> Result<ClassName> {
//!     ClassName::load(env, loader)
//! }
//!
//! fn update(env: &mut Env, binding: &ClassName, object: &JObject, other: &JObject) -> Result<()> {
//!     let receiver = binding.bind(env, object)?;
//!     let name = env.new_string("hello")?;
//!     binding.funcA_named(env, ClassNameFuncAArgs { b: 42, a: &name })?;
//!     receiver.set_my_field(env, 1.5)?;
//!     let _result = receiver.funcC(env, other)?;
//!     Ok(())
//! }
//! ```
//!
//! The positional form `binding.funcA(env, &name, 42)` uses the same descriptor.
//! For methods with parameters, the macro generates a named struct and a
//! `_named` method. The struct's field declaration order determines JNI order.
//! Callers can list the fields in any order.
//!
//! Keep the binding returned by `load` for repeated updates. Use `as rust_name`
//! after a method's parameter list to distinguish overloads. Fields generate
//! `get_name` and `set_name`
//! methods. A `final` field only generates a getter. Use `String` or
//! `java.lang.String` for Java strings and fully qualified names for other
//! object types. Pass null with `JObject::null()` or `JString::null()`.
//! Object results are optional local references in the current JNI frame.
//! For a host with its own loader, pass `LoaderContext::Loader` explicitly.
//! `FromObject` tries the thread context loader first.
//!
//! Binding a receiver checks its type once. Each call promotes the weak class
//! reference for the duration of dispatch. The first successful lookup caches
//! the ID on that binding. There is no process-wide class or member cache.
//! JNI errors, including pending Java exceptions, are returned to the caller.
//!
//! # Handwritten descriptors
//!
//! Derive [`JniArgs`] on a named struct with at most one lifetime. By default
//! fields follow declaration order. Use `#[jni(index = N)]` to reserve a
//! zero-based Java parameter position. Unindexed fields fill the remaining
//! positions in declaration order. `#[jni(ignore)]` omits Rust-only metadata
//! from both the argument count and conversion. Duplicate or out-of-range
//! indices and conflicting options are compile errors.
//!
//! ```no_run
//! use kale_jni::{ClassBinding, JavaStaticMethodDescriptor, JniArgs, jni};
//! use jni::{Env, errors::Result, jni_sig, jni_str, objects::JString};
//!
//! #[derive(JniArgs)]
//! struct FuncAArgs<'a> {
//!     #[jni(index = 1)]
//!     b: i32,
//!     #[jni(ignore)]
//!     _label: &'a str,
//!     a: &'a JString<'a>,
//! }
//!
//! static FUNC_A: JavaStaticMethodDescriptor<FuncAArgs<'static>, ()> =
//!     JavaStaticMethodDescriptor::new(0, jni_str!("funcA"), jni_sig!("(Ljava/lang/String;I)V"));
//!
//! fn update(env: &mut Env, binding: &ClassBinding<1>) -> Result<()> {
//!     let name = env.new_string("hello")?;
//!     FUNC_A.call(env, binding, FuncAArgs { b: 42, _label: "update", a: &name })
//! }
//! ```
//!
//! Give each descriptor a distinct slot within the binding. The descriptor
//! checks the argument count, value types and object classes before packing
//! the array for JNI. For instance methods, pass a [`Receiver`] from
//! [`ClassBinding::bind`].

extern crate self as kale_jni;

pub use jni;
pub use kale_jni_macros::{JniArgs, declare_java_access};

mod args;
mod descriptor;
mod registry;

pub use args::{JniArg, JniArgs, JniReturn};
pub use descriptor::{
    ClassBinding, JavaConstructorDescriptor, JavaFieldDescriptor, JavaMethodDescriptor,
    JavaStaticFieldDescriptor, JavaStaticMethodDescriptor, Receiver,
};
pub use registry::{JavaBinding, LoaderRegistry};
