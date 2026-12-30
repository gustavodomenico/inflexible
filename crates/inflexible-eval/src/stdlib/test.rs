//! `test`: assertions for test files; only importable inside `tests/` (SPEC 12.2, 13.2).

use super::{native, take};
use crate::fatal::Fatal;
use crate::native::{Context, NativeModule};
use crate::value::Value;

pub static MODULE: NativeModule = NativeModule {
    name: "test",
    functions: &[native("test", "equal", 2, equal)],
    constants: &[],
    types: &[],
    tests_only: true,
};

/// `Ok(Unit)` when the values are equal, otherwise `Err` describing both.
fn equal(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [actual, expected] = take(args)?;
    if actual == expected {
        Ok(Value::ok(Value::unit()))
    } else {
        let message = format!("expected {}, found {}", expected.show(), actual.show());
        Ok(Value::err(Value::string(message)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stdlib::testing::{call, int, ints, string};

    #[test]
    fn equal_values_pass() {
        assert_eq!(
            call(&MODULE, "equal", vec![ints(&[1, 2]), ints(&[1, 2])]),
            Ok(Value::ok(Value::unit()))
        );
        assert!(MODULE.tests_only);
    }

    #[test]
    fn different_values_explain_the_failure() {
        assert_eq!(
            call(&MODULE, "equal", vec![int(12_345), int(3)]),
            Ok(Value::err(string("expected 3, found 12_345")))
        );
        assert_eq!(
            call(
                &MODULE,
                "equal",
                vec![string("a"), Value::some(string("b"))]
            ),
            Ok(Value::err(string("expected Some(\"b\"), found \"a\"")))
        );
    }
}
