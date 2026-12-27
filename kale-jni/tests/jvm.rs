//! Run with a JDK (11 or newer) using cargo test -p kale-jni --test jvm -- --ignored.
#![cfg(not(target_os = "android"))]

use jni::{
    Env, InitArgsBuilder, JavaVM,
    errors::{Error, Result},
    jni_sig, jni_str,
    objects::{JClassLoader, JObject},
    refs::LoaderContext,
};
use kale_jni::{
    ClassBinding, JavaFieldDescriptor, JavaMethodDescriptor, JniArgs, declare_java_access, jni,
};
use std::{fs, process::Command};

declare_java_access! {
    class my.example.ClassName {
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

fn exercise(env: &mut Env, fixture: &Fixture) -> Result<ClassName> {
    let loader = env.new_object(jni_str!("Fixture"), jni_sig!("()V"), &[])?;
    let loader = env.cast_local::<JClassLoader>(loader)?;
    let context = LoaderContext::Loader(&loader);
    let binding = ClassName::load(env, &context)?;
    let class = context.load_class(env, jni_str!("my.example.ClassName"), false)?;
    fixture.watch(env, &class)?;
    let object = env.new_object(&class, jni_sig!("()V"), &[])?;
    let receiver = binding.bind(env, &object)?;
    let other_class = context.load_class(env, jni_str!("my.example.OtherClass"), false)?;
    let other = env.new_object(&other_class, jni_sig!("()V"), &[])?;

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
    let fixture = vm.with_local_frame(16, |env| Fixture::load(env, &LoaderContext::None))?;
    for _ in 0..2 {
        let binding = vm.with_local_frame(64, |env| exercise(env, &fixture))?;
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
            Ok(())
        })?;
    }
    Ok(())
}
