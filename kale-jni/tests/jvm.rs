//! Run with a JDK (11 or newer) using cargo test -p kale-jni --test jvm -- --ignored.
#![cfg(not(target_os = "android"))]

use jni::{
    Env, EnvUnowned, InitArgsBuilder, JavaVM, NativeMethod,
    errors::{Error, Result},
    jni_sig, jni_str,
    objects::{JClass, JClassLoader, JObject, JThread},
    refs::LoaderContext,
    strings::JNIString,
    sys::jint,
};
use kale_jni::{
    ClassBinding, JavaFieldDescriptor, JavaMethodDescriptor, JniArgs, LoaderRegistry,
    declare_java_access, jni,
};
use std::{
    ffi::c_void,
    fs,
    process::Command,
    sync::{
        Arc, Barrier, OnceLock,
        atomic::{AtomicUsize, Ordering},
    },
};

declare_java_access! {
    class my.example.ClassName {
        public new();
        public new(int initialType) as with_type;
        public static void funcA(String a, int b);
        public String funcC(my.example.OtherClass c);
        public double my_field;
        public int type;
        public my.example.OtherClass other;
        public static int count;
        public static final String label;
        public final static int version;
        public int add(int x) as increment;
        public int add(int x, int y);
        public int subtract(int left, int right);
        public int r#match(int r#type);
        public int kind();
        public boolean flip(boolean b);
        public void fail();
        public int missing();
        public int sumInts(int[] values);
        public int countOthers(my.example.OtherClass[] values);
        public int sumMatrix(int[][] matrix);
        public static int nativeDouble(int value);
    }
}

declare_java_access! {
    class my.example.ClassName$Inner {
        public new(int value);
        public final int value;
        public int getValue();
    }
}

declare_java_access! {
    class my.example.ReentrantInit {
        public static int read();
    }
}

declare_java_access! {
    class my.example.SubClassName {
        public double my_field;
        public int kind();
    }
}

declare_java_access! {
    class java.lang.String as JavaString {
        public String concat(String str);
        public boolean equals(java.lang.Object anObject);
    }
}

declare_java_access! {
    class java.lang.ref.WeakReference {
        public java.lang.Object get();
    }
}

declare_java_access! {
    class Fixture {
        public static void watch(java.lang.Class target);
        public static boolean collected();
    }
}

#[derive(JniArgs)]
struct Subtract {
    #[jni(index = 1)]
    right: i32,
    #[jni(ignore)]
    _label: &'static str,
    #[jni(index = 0)]
    left: i32,
}

static SUBTRACT: JavaMethodDescriptor<Subtract, i32> =
    JavaMethodDescriptor::new(0, jni_str!("subtract"), jni_sig!("(II)I"));

static WRONG_RETURN: JavaMethodDescriptor<Subtract, i64> =
    JavaMethodDescriptor::new(1, jni_str!("subtract"), jni_sig!("(II)I"));

static WRONG_ARGS: JavaMethodDescriptor<Subtract, i32> =
    JavaMethodDescriptor::new(1, jni_str!("subtract"), jni_sig!("(JI)I"));

static CONFLICT: JavaMethodDescriptor<Subtract, i32> =
    JavaMethodDescriptor::new(0, jni_str!("add"), jni_sig!("(II)I"));

static OUT_OF_BOUNDS: JavaMethodDescriptor<Subtract, i32> =
    JavaMethodDescriptor::new(2, jni_str!("subtract"), jni_sig!("(II)I"));

static GOOD_FIELD: JavaFieldDescriptor<f64> =
    JavaFieldDescriptor::new(1, jni_str!("my_field"), jni_sig!("D"));

static WRONG_FIELD_TYPE: JavaFieldDescriptor<i32> =
    JavaFieldDescriptor::new(1, jni_str!("my_field"), jni_sig!("D"));

static REGISTRY: LoaderRegistry = LoaderRegistry::new();
static NATIVE_REGISTRATIONS: AtomicUsize = AtomicUsize::new(0);
static REENTRANT_CALLS: AtomicUsize = AtomicUsize::new(0);
static REENTRANT_BINDING: OnceLock<Arc<ReentrantInit>> = OnceLock::new();

extern "system" fn native_double(_env: EnvUnowned, _class: JClass, value: jint) -> jint {
    value * 2
}

extern "system" fn native_trigger(_env: EnvUnowned, _class: JClass) -> jint {
    REENTRANT_CALLS.fetch_add(1, Ordering::SeqCst);
    // Reenter Rust during `<clinit>` triggered by `ReentrantInit::read` lookup.
    if let Some(binding) = REENTRANT_BINDING.get() {
        let vm = JavaVM::singleton().expect("vm");
        let _ = vm.with_top_local_frame(|env| binding.read(env));
    }
    42
}

fn register_class_name_natives(env: &mut Env, class: &JClass) -> Result<()> {
    NATIVE_REGISTRATIONS.fetch_add(1, Ordering::SeqCst);
    let name = JNIString::new("nativeDouble");
    let sig = JNIString::new("(I)I");
    let methods =
        [unsafe { NativeMethod::from_raw_parts(&name, &sig, native_double as *mut c_void) }];
    unsafe { env.register_native_methods(class, &methods) }
}

fn register_reentrant_natives(env: &mut Env, class: &JClass) -> Result<()> {
    let name = JNIString::new("nativeTrigger");
    let sig = JNIString::new("()I");
    let methods =
        [unsafe { NativeMethod::from_raw_parts(&name, &sig, native_trigger as *mut c_void) }];
    unsafe { env.register_native_methods(class, &methods) }
}

fn check_loader_context(env: &mut Env) -> Result<()> {
    let registry = LoaderRegistry::new();
    let thread = JThread::current_thread(env)?;
    let original = thread.get_context_class_loader(env)?;
    let loader = env.new_object(jni_str!("Fixture"), jni_sig!("()V"), &[])?;
    let loader = env.cast_local::<JClassLoader>(loader)?;
    let binding = registry.get::<ClassName>(env, &LoaderContext::Loader(&loader))?;
    let object = binding.new(env)?;
    let context = LoaderContext::FromObject(&object);
    let first = registry.get::<ClassName>(env, &context)?;
    let default = registry.get::<ClassName>(env, &LoaderContext::None)?;
    assert!(Arc::ptr_eq(&first, &default));
    thread.set_context_class_loader(env, &loader)?;
    let second = registry.get::<ClassName>(env, &context);
    let changed = registry.get::<ClassName>(env, &LoaderContext::None);
    thread.set_context_class_loader(env, &original)?;
    assert!(!first.is_instance_of(env, &object)?);
    assert!(second?.is_instance_of(env, &object)?);
    assert!(Arc::ptr_eq(&changed?, &binding));
    Ok(())
}

fn check_registration_retry(env: &mut Env) -> Result<()> {
    let registry = LoaderRegistry::new();
    let loader = env.new_object(jni_str!("Fixture"), jni_sig!("()V"), &[])?;
    let loader = env.cast_local::<JClassLoader>(loader)?;
    let context = LoaderContext::Loader(&loader);
    let failed = registry.get_with_natives::<ClassName>(env, &context, |env, _| {
        let nested = registry.get_with_natives::<ClassName>(env, &context, |_, _| unreachable!());
        assert!(matches!(nested, Err(Error::IllegalMonitorState)));
        Err(Error::WrongObjectType)
    });
    assert!(matches!(failed, Err(Error::WrongObjectType)));
    let binding =
        registry.get_with_natives::<ClassName>(env, &context, register_class_name_natives)?;
    assert_eq!(binding.nativeDouble(env, 9)?, 18);
    Ok(())
}

fn check_concurrent_registration(vm: &JavaVM) -> Result<()> {
    let registry = LoaderRegistry::new();
    let loader = vm.with_local_frame(16, |env| {
        let loader = env.new_object(jni_str!("Fixture"), jni_sig!("()V"), &[])?;
        env.new_global_ref(&env.cast_local::<JClassLoader>(loader)?)
    })?;
    let start = Barrier::new(4);
    let calls = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                vm.attach_current_thread_for_scope(|env| -> Result<()> {
                    start.wait();
                    let binding = registry.get_with_natives::<ClassName>(
                        env,
                        &LoaderContext::Loader(&loader),
                        |env, class| {
                            calls.fetch_add(1, Ordering::SeqCst);
                            std::thread::sleep(std::time::Duration::from_millis(50));
                            register_class_name_natives(env, class)
                        },
                    )?;
                    assert_eq!(binding.nativeDouble(env, 21)?, 42);
                    Ok(())
                })
                .unwrap();
            });
        }
    });
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    Ok(())
}

fn exercise(env: &mut Env, fixture: &Fixture, round: usize) -> Result<Arc<ClassName>> {
    let loader = env.new_object(jni_str!("Fixture"), jni_sig!("()V"), &[])?;
    let loader = env.cast_local::<JClassLoader>(loader)?;
    let context = LoaderContext::Loader(&loader);
    let before_regs = NATIVE_REGISTRATIONS.load(Ordering::SeqCst);
    let binding =
        REGISTRY.get_with_natives::<ClassName>(env, &context, register_class_name_natives)?;
    assert_eq!(NATIVE_REGISTRATIONS.load(Ordering::SeqCst), before_regs + 1);
    // Repeated lookup in the same loader hits the weak cache and does not re-register natives.
    let cached =
        REGISTRY.get_with_natives::<ClassName>(env, &context, register_class_name_natives)?;
    assert!(Arc::ptr_eq(&binding, &cached));
    assert_eq!(NATIVE_REGISTRATIONS.load(Ordering::SeqCst), before_regs + 1);
    assert_eq!(binding.nativeDouble(env, 21)?, 42);

    let class = binding.class(env)?;
    fixture.watch(env, &class)?;
    let object = binding.new(env)?;
    let constructed = binding.with_type(env, 99)?;
    assert_eq!(binding.bind(env, &constructed)?.get_type(env)?, 99);
    assert!(binding.is_instance_of(env, &object)?);
    let receiver = binding.bind(env, &object)?;
    let other_class = context.load_class(env, jni_str!("my.example.OtherClass"), false)?;
    let other = env.new_object(&other_class, jni_sig!("()V"), &[])?;

    // Nested class (`$`) constructor, final field, and instance method.
    let inner_binding = REGISTRY.get::<ClassNameInner>(env, &context)?;
    let inner_obj = inner_binding.new(env, 123)?;
    let inner_ref = inner_binding.bind(env, &inner_obj)?;
    assert_eq!(inner_ref.get_value(env)?, 123);
    assert_eq!(inner_ref.getValue(env)?, 123);

    // Primitive, object, and multi-dimensional arrays + runtime array type validation.
    let int_arr = env.new_int_array(3)?;
    int_arr.set_region(env, 0, &[4, 5, 6])?;
    assert_eq!(receiver.sumInts(env, &int_arr)?, 15);
    let float_arr = env.new_float_array(2)?;
    assert!(matches!(
        receiver.sumInts(env, &float_arr),
        Err(Error::WrongObjectType)
    ));
    let other_arr = env.new_object_array(2, &other_class, &other)?;
    assert_eq!(receiver.countOthers(env, &other_arr)?, 2);
    assert_eq!(receiver.countOthers(env, &JObject::null())?, -1);
    assert!(matches!(
        receiver.countOthers(env, &int_arr),
        Err(Error::WrongObjectType)
    ));
    let matrix = env.new_object_array(2, jni_str!("[I"), &int_arr)?;
    assert_eq!(receiver.sumMatrix(env, &matrix)?, 30);

    // Java `<clinit>` reentering Rust during lookup (run once on first round).
    if round == 0 {
        let reentrant = REGISTRY.get_with_natives::<ReentrantInit>(
            env,
            &context,
            register_reentrant_natives,
        )?;
        let _ = REENTRANT_BINDING.set(reentrant.clone());
        assert_eq!(reentrant.read(env)?, 42);
        assert_eq!(REENTRANT_CALLS.load(Ordering::SeqCst), 1);
    }

    let name = env.new_string("abc")?;
    binding.funcA_named(env, ClassNameFuncAArgs { b: 7, a: &name })?;
    assert_eq!(binding.get_count(env)?, 10);
    binding.set_count(env, 1)?;
    assert_eq!(binding.get_count(env)?, 1);
    assert_eq!(binding.get_label(env)?.unwrap().try_to_string(env)?, "test");
    assert_eq!(binding.get_version(env)?, 2);
    receiver.set_my_field(env, 1.5)?;
    assert_eq!(receiver.get_my_field(env)?, 1.5);
    receiver.set_type(env, 7)?;
    assert_eq!(receiver.get_type(env)?, 7);
    assert_eq!(receiver.r#match(env, 3)?, 13);
    let match_args = ClassNameMatchArgs { r#type: 5 };
    assert_eq!(receiver.match_named(env, match_args)?, 15);
    let _copied = receiver;
    assert_eq!(_copied.kind(env)?, 1);
    assert_eq!(receiver.increment(env, 4)?, 5);
    assert_eq!(receiver.add(env, 4, 8)?, 12);
    assert_eq!(
        receiver.subtract_named(env, ClassNameSubtractArgs { right: 4, left: 9 })?,
        5
    );
    let sub_binding = SubClassName::load(env, &context)?;
    let sub_class = context.load_class(env, jni_str!("my.example.SubClassName"), false)?;
    let sub_object = env.new_object(&sub_class, jni_sig!("()V"), &[])?;
    let base_view = binding.bind(env, &sub_object)?;
    let sub_view = sub_binding.bind(env, &sub_object)?;
    assert_eq!(base_view.kind(env)?, 2);
    assert_eq!(sub_view.kind(env)?, 2);
    base_view.set_my_field(env, 3.25)?;
    assert_eq!(base_view.get_my_field(env)?, 3.25);
    assert_eq!(sub_view.get_my_field(env)?, 9.5);

    assert!(matches!(receiver.fail(env), Err(Error::JavaException)));
    assert!(env.exception_check());
    env.exception_clear();
    assert_eq!(receiver.kind(env)?, 1);

    let manual = ClassBinding::<2>::load(env, &context, jni_str!("my.example.ClassName"))?;
    let target = manual.bind(env, &object)?;
    let args = || Subtract {
        right: 4,
        _label: "Rust-only metadata",
        left: 9,
    };
    assert_eq!(SUBTRACT.call(env, &target, args())?, 5);
    assert!(matches!(
        WRONG_RETURN.call(env, &target, args()),
        Err(Error::WrongObjectType)
    ));
    assert!(matches!(
        WRONG_ARGS.call(env, &target, args()),
        Err(Error::WrongObjectType)
    ));
    assert!(matches!(
        CONFLICT.call(env, &target, args()),
        Err(Error::WrongObjectType)
    ));
    assert!(matches!(
        OUT_OF_BOUNDS.call(env, &target, args()),
        Err(Error::WrongObjectType)
    ));
    assert!(matches!(
        WRONG_FIELD_TYPE.get(env, &target),
        Err(Error::WrongObjectType)
    ));
    assert_eq!(GOOD_FIELD.get(env, &target)?, 1.5);
    assert!(matches!(
        WRONG_FIELD_TYPE.get(env, &target),
        Err(Error::WrongObjectType)
    ));

    // Bootstrap class (null ClassLoader) with object parameters including java.lang.Object.
    let java_string = JavaString::load(env, &LoaderContext::None)?;
    let hello = env.new_string("hello")?;
    let world = env.new_string(" world")?;
    let string_ref = java_string.bind(env, &hello)?;
    assert_eq!(
        string_ref
            .concat(env, &world)?
            .unwrap()
            .try_to_string(env)?,
        "hello world"
    );
    assert!(string_ref.equals(env, &hello)?);
    assert!(!string_ref.equals(env, &object)?);

    // Standard library class whose package contains a Rust keyword (`ref`).
    let weak_ref_class = WeakReference::load(env, &LoaderContext::None)?;
    let weak_obj = env.new_object(
        jni_str!("java/lang/ref/WeakReference"),
        jni_sig!("(Ljava/lang/Object;)V"),
        &[(&hello).into()],
    )?;
    let weak_ref = weak_ref_class.bind(env, &weak_obj)?;
    assert!(weak_ref.get(env)?.is_some());
    assert!(receiver.flip(env, false)?);
    assert!(
        receiver
            .funcC_named(
                env,
                ClassNameFuncCArgs {
                    c: &JObject::null()
                }
            )?
            .is_none()
    );
    assert!(receiver.get_other(env)?.is_none());
    receiver.set_other(env, &other)?;
    let arg = receiver.get_other(env)?.unwrap();
    assert_eq!(
        receiver.funcC(env, &arg)?.unwrap().try_to_string(env)?,
        "hello"
    );
    assert!(matches!(
        receiver.funcC(env, &object),
        Err(Error::WrongObjectType)
    ));
    assert!(matches!(
        receiver.set_other(env, &object),
        Err(Error::WrongObjectType)
    ));
    assert!(matches!(
        binding.bind(env, &other),
        Err(Error::WrongObjectType)
    ));
    assert!(matches!(
        binding.bind(env, &JObject::null()),
        Err(Error::NullPtr(_))
    ));
    for _ in 0..2 {
        assert!(matches!(
            receiver.missing(env),
            Err(Error::MethodNotFound { .. })
        ));
        assert!(!env.exception_check());
    }
    Ok(binding)
}

#[test]
#[ignore = "requires a JDK and a JVM with explicit GC enabled"]
fn weak_bindings() -> Result<()> {
    struct Classes(std::path::PathBuf);
    impl Drop for Classes {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    let output = std::env::temp_dir().join(format!("kale-jni-{}", std::process::id()));
    fs::create_dir(&output).unwrap();
    let classes = Classes(output);
    let status = Command::new("javac")
        .arg("-d")
        .arg(&classes.0)
        .args(["tests/ClassName.java", "tests/Fixture.java"])
        .status()
        .unwrap();
    assert!(status.success());
    let args = InitArgsBuilder::new()
        .option(format!("-Djava.class.path={}", classes.0.display()))
        .option("-Xcheck:jni")
        .build()
        .unwrap();
    let vm = JavaVM::new(args).unwrap();
    check_concurrent_registration(&vm)?;
    vm.with_local_frame(32, check_loader_context)?;
    vm.with_local_frame(32, check_registration_retry)?;
    let fixture = vm.with_local_frame(16, |env| Fixture::load(env, &LoaderContext::None))?;
    for round in 0..2 {
        let binding = vm.with_local_frame(128, |env| exercise(env, &fixture, round))?;
        std::thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| {
                    vm.attach_current_thread_for_scope(|env| -> Result<()> {
                        for _ in 0..100 {
                            assert_eq!(binding.get_count(env)?, 1);
                        }
                        Ok(())
                    })
                    .unwrap();
                });
            }
        });
        vm.with_local_frame(16, |env| -> Result<()> {
            assert!(
                fixture.collected(env)?,
                "GC did not collect the fixture within the test window"
            );
            assert!(matches!(binding.get_count(env), Err(Error::ObjectFreed)));
            REGISTRY.prune(env)?;
            Ok(())
        })?;
    }
    // Live host object audit: a global object reference pins its class/loader
    // until dropped; once dropped, GC collects them even while Rust keeps both
    // `LoaderRegistry` and the weak `ClassBinding`.
    let (pinned_binding, live_host) = vm.with_local_frame(32, |env| -> Result<_> {
        let loader = env.new_object(jni_str!("Fixture"), jni_sig!("()V"), &[])?;
        let loader = env.cast_local::<JClassLoader>(loader)?;
        let context = LoaderContext::Loader(&loader);
        let binding =
            REGISTRY.get_with_natives::<ClassName>(env, &context, register_class_name_natives)?;
        let class = binding.class(env)?;
        fixture.watch(env, &class)?;
        let host = binding.new(env)?;
        let host_global = env.new_global_ref(&host)?;
        Ok((binding, host_global))
    })?;
    vm.with_local_frame(16, |env| -> Result<()> {
        assert_eq!(pinned_binding.nativeDouble(env, 7)?, 14);
        assert!(pinned_binding.bind(env, &live_host).is_ok());
        Ok(())
    })?;
    drop(live_host);
    vm.with_local_frame(16, |env| -> Result<()> {
        assert!(
            fixture.collected(env)?,
            "GC did not collect the fixture after dropping live host object"
        );
        assert!(matches!(
            pinned_binding.nativeDouble(env, 7),
            Err(Error::ObjectFreed)
        ));
        Ok(())
    })?;
    Ok(())
}
