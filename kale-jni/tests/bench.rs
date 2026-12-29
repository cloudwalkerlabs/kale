//! End-to-end JNI dispatch benchmark comparing `kale-jni`, `jni::bind_java_type!`,
//! and uncached `Env::call_method` (the mechanism used by `JavaObject::try_call`).
//!
//! Run in release mode with a JDK:
//! `cargo test --release -p kale-jni --test bench -- --ignored --nocapture`
#![cfg(not(target_os = "android"))]

use jni::{
    InitArgsBuilder, JavaVM, bind_java_type,
    errors::Result,
    jni_sig, jni_str,
    objects::{JObject, JValue},
    refs::LoaderContext,
    signature::RuntimeMethodSignature,
    strings::JNIString,
};
use kale_jni::{declare_java_access, jni};
use std::{fs, hint::black_box, process::Command, time::Instant};

declare_java_access! {
    class my.example.ClassName {
        public new();
        public int add(int x, int y);
        public String funcC(my.example.OtherClass c);
    }
}

bind_java_type! {
    pub BoundClassName => "my.example.ClassName",
    methods {
        fn add(x: jint, y: jint) -> jint,
    },
}

#[test]
#[ignore = "benchmark; run in release mode with a JDK"]
fn dispatch_cost_comparison() -> Result<()> {
    struct Classes(std::path::PathBuf);
    impl Drop for Classes {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    let output = std::env::temp_dir().join(format!("kale-jni-bench-{}", std::process::id()));
    fs::create_dir(&output).unwrap();
    let classes = Classes(output);
    let status = Command::new("javac")
        .arg("-d")
        .arg(&classes.0)
        .args(["tests/ClassName.java"])
        .status()
        .unwrap();
    assert!(status.success());

    let args = InitArgsBuilder::new()
        .option(format!("-Djava.class.path={}", classes.0.display()))
        .build()
        .unwrap();
    let vm = JavaVM::new(args).unwrap();

    const WARMUP: usize = 5_000;
    const ITERS: usize = 200_000;

    vm.with_local_frame(64, |env| -> Result<()> {
        let t0 = Instant::now();
        let kale_binding = ClassName::load(env, &LoaderContext::None)?;
        let obj = kale_binding.new(env)?;
        let kale_receiver = kale_binding.bind(env, &obj)?;
        let cold_kale_first = kale_receiver.add(env, 1, 2)?;
        let cold_kale = t0.elapsed();
        assert_eq!(cold_kale_first, 3);

        let t0 = Instant::now();
        let bound = env.as_cast::<BoundClassName>(&obj)?;
        let cold_bound_first = bound.add(env, 1, 2)?;
        let cold_bound = t0.elapsed();
        assert_eq!(cold_bound_first, 3);

        let t0 = Instant::now();
        let sig = RuntimeMethodSignature::from_str("(II)I")?;
        let cold_raw_first = env
            .call_method(
                &obj,
                JNIString::new("add"),
                sig.method_signature(),
                &[JValue::Int(1), JValue::Int(2)],
            )?
            .i()?;
        let cold_raw = t0.elapsed();
        assert_eq!(cold_raw_first, 3);

        let other_class = env.find_class(jni_str!("my/example/OtherClass"))?;
        let other = env.new_object(&other_class, jni_sig!("()V"), &[])?;
        let _ = kale_receiver.funcC(env, &other)?;

        // Warmup JVM JIT and caches.
        for i in 0..WARMUP {
            let n = i as i32;
            black_box(kale_receiver.add(env, n, 1)?);
            black_box(bound.add(env, n, 1)?);
            let sig = RuntimeMethodSignature::from_str("(II)I")?;
            black_box(
                env.call_method(
                    &obj,
                    JNIString::new("add"),
                    sig.method_signature(),
                    &[JValue::Int(n), JValue::Int(1)],
                )?
                .i()?,
            );
        }

        // Warmed primitive dispatch: kale-jni (bound receiver)
        let start = Instant::now();
        let mut sum = 0i64;
        for i in 0..ITERS {
            sum += i64::from(kale_receiver.add(env, black_box(i as i32), 1)?);
        }
        let kale_bound_dur = start.elapsed();
        black_box(sum);

        // Warmed primitive dispatch: kale-jni (bind + call per invocation)
        let start = Instant::now();
        let mut sum = 0i64;
        for i in 0..ITERS {
            let r = kale_binding.bind(env, &obj)?;
            sum += i64::from(r.add(env, black_box(i as i32), 1)?);
        }
        let kale_rebind_dur = start.elapsed();
        black_box(sum);

        // Warmed primitive dispatch: jni::bind_java_type!
        let start = Instant::now();
        let mut sum = 0i64;
        for i in 0..ITERS {
            sum += i64::from(bound.add(env, black_box(i as i32), 1)?);
        }
        let jni_bound_dur = start.elapsed();
        black_box(sum);

        // Warmed primitive dispatch: raw call_method + RuntimeMethodSignature::from_str
        let start = Instant::now();
        let mut sum = 0i64;
        for i in 0..ITERS {
            let sig = RuntimeMethodSignature::from_str("(II)I")?;
            sum += i64::from(
                env.call_method(
                    &obj,
                    JNIString::new("add"),
                    sig.method_signature(),
                    &[JValue::Int(black_box(i as i32)), JValue::Int(1)],
                )?
                .i()?,
            );
        }
        let raw_dur = start.elapsed();
        black_box(sum);

        // Warmed object-parameter dispatch (includes reference class validation):
        let start = Instant::now();
        for _ in 0..ITERS {
            let res = kale_receiver.funcC(env, black_box(&other))?;
            if let Some(s) = res {
                env.delete_local_ref(s);
            }
        }
        let kale_obj_dur = start.elapsed();

        let start = Instant::now();
        for _ in 0..ITERS {
            let sig =
                RuntimeMethodSignature::from_str("(Lmy/example/OtherClass;)Ljava/lang/String;")?;
            let res: JObject = env
                .call_method(
                    &obj,
                    JNIString::new("funcC"),
                    sig.method_signature(),
                    &[JValue::Object(black_box(&other))],
                )?
                .l()?;
            if !res.is_null() {
                env.delete_local_ref(res);
            }
        }
        let raw_obj_dur = start.elapsed();

        let ns = |d: std::time::Duration| d.as_nanos() as f64 / ITERS as f64;
        println!("=== Cold first call ===");
        println!("  kale-jni (load+new+bind+call):  {cold_kale:?}");
        println!("  jni::bind_java_type!:           {cold_bound:?}");
        println!("  raw call_method + parse sig:    {cold_raw:?}");
        println!("=== Warmed dispatch ({ITERS} iters) ===");
        println!(
            "  kale-jni (reused Receiver):     {:.1} ns/call",
            ns(kale_bound_dur)
        );
        println!(
            "  kale-jni (bind + call):         {:.1} ns/call",
            ns(kale_rebind_dur)
        );
        println!(
            "  jni::bind_java_type!:           {:.1} ns/call",
            ns(jni_bound_dur)
        );
        println!(
            "  raw call_method (try_call):     {:.1} ns/call",
            ns(raw_dur)
        );
        println!(
            "  kale-jni speedup vs try_call:   {:.2}x (reused), {:.2}x (rebind)",
            raw_dur.as_secs_f64() / kale_bound_dur.as_secs_f64(),
            raw_dur.as_secs_f64() / kale_rebind_dur.as_secs_f64(),
        );
        println!("=== Warmed object-param dispatch ({ITERS} iters) ===");
        println!(
            "  kale-jni (with type check):     {:.1} ns/call",
            ns(kale_obj_dur)
        );
        println!(
            "  raw call_method (try_call):     {:.1} ns/call",
            ns(raw_obj_dur)
        );
        println!(
            "  kale-jni speedup vs try_call:   {:.2}x",
            raw_obj_dur.as_secs_f64() / kale_obj_dur.as_secs_f64(),
        );
        Ok(())
    })
}
