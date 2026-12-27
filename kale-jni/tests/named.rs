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
