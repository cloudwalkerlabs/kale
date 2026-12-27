use kale_jni::{JniArgs, jni::JValue};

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
