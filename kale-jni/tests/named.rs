#![deny(unused_variables)]

use kale_jni::{JniArgs, declare_java_access, jni::JValue};

#[derive(JniArgs)]
struct Scalars {
    first: i32,
    second: i32,
    enabled: bool,
    weight: f64,
}

#[test]
fn declaration_order_determines_jni_order() {
    let args = Scalars {
        second: 4,
        enabled: true,
        weight: 1.5,
        first: 9,
    };
    let values = Scalars::into_values(args);
    assert!(matches!(
        values,
        [
            JValue::Int(9),
            JValue::Int(4),
            JValue::Bool(true),
            JValue::Double(1.5)
        ]
    ));
}

#[test]
fn explicit_indices_reserve_positions_and_ignore_omits_metadata() {
    #[derive(JniArgs)]
    struct Args<'a> {
        first: i32,
        #[jni(ignore)]
        _label: &'a str,
        second: i32,
        #[jni(index = 0)]
        enabled: bool,
    }

    let values = Args::into_values(Args {
        first: 9,
        _label: "local",
        second: 4,
        enabled: true,
    });
    assert!(matches!(
        values,
        [JValue::Bool(true), JValue::Int(9), JValue::Int(4)]
    ));
}

#[test]
fn all_ignored_fields_produce_no_arguments() {
    #[derive(JniArgs)]
    struct Args {
        #[jni(ignore)]
        _metadata: String,
    }

    let values = Args::into_values(Args {
        _metadata: String::new(),
    });
    assert!(values.is_empty());
}

declare_java_access! {
    class com.example.ManyParams {
        public static void call(int a, int b, int c, int d, int e, int f);
    }
}

#[test]
fn generated_args_support_debug_and_copy() {
    let args = ManyParamsCallArgs {
        a: 1,
        b: 2,
        c: 3,
        d: 4,
        e: 5,
        f: 6,
    };
    let copied = args;
    assert_eq!(format!("{args:?}"), format!("{copied:?}"));
}
