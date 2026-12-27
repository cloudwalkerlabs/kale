//! Run with a JDK (11 or newer) using cargo test -p kale-jni --test jvm -- --ignored.
#![cfg(not(target_os = "android"))]

use jni::{
    Env, InitArgsBuilder, JavaVM,
    errors::{Error, Result},
    jni_sig, jni_str,
    objects::{JClassLoader, JObject},
    refs::LoaderContext,
};
use kale_jni::{declare_java_access, jni};
use std::{fs, process::Command};

declare_java_access! {
    class my.example.ClassName {
        public static void funcA(String a, int b);
        public String funcC(my.example.OtherClass c);
        public double my_field;
        public my.example.OtherClass other;
        public static int count;
        public static final String label;
        public int add(int x) as increment;
        public int add(int x, int y);
        public boolean flip(boolean b);
        public int missing();
    }
}

declare_java_access! {
    class Fixture {
        public static void watch(java.lang.Class target);
        public static boolean collected();
    }
}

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
    binding.funcA(env, &name, 7)?;
    assert_eq!(binding.get_count(env)?, 10);
    binding.set_count(env, 1)?;
    assert_eq!(binding.get_count(env)?, 1);
    assert_eq!(binding.get_label(env)?.unwrap().try_to_string(env)?, "test");
    receiver.set_my_field(env, 1.5)?;
    assert_eq!(receiver.get_my_field(env)?, 1.5);
    assert_eq!(receiver.increment(env, 4)?, 5);
    assert_eq!(receiver.add(env, 4, 8)?, 12);
    assert!(receiver.flip(env, false)?);
    assert!(receiver.funcC(env, &JObject::null())?.is_none());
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
