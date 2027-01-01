//! `int`: arbitrary precision integers (SPEC 13.2).

use num_bigint::{BigInt, BigUint, Sign};
use num_integer::Integer;
use num_traits::{Signed, ToPrimitive, Zero};

use super::{method, take};
use crate::fatal::Fatal;
use crate::native::{Context, NativeModule};
use crate::value::Value;

pub static MODULE: NativeModule = NativeModule {
    name: "int",
    functions: &[
        method("int", "toString", 1, to_string),
        method("int", "toFloat", 1, to_float),
        method("int", "absolute", 1, absolute),
        method("int", "min", 2, min),
        method("int", "max", 2, max),
        method("int", "power", 2, power),
        method("int", "compare", 2, compare),
    ],
    constants: &[],
    types: &[],
    tests_only: false,
};

/// Plain digits, with a leading `-` when negative (no `_` separators).
fn to_string(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [n] = take(args)?;
    Ok(Value::string(n.as_int()?.to_string()))
}

/// The nearest float; a fatal error when the integer is beyond the range of floats.
fn to_float(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [n] = take(args)?;
    let x = n.as_int()?.to_f64().unwrap_or(f64::INFINITY);
    Value::float(x)
}

fn absolute(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [n] = take(args)?;
    let value = n.as_int()?;
    if value.is_negative() {
        Ok(Value::int(value.abs()))
    } else {
        Ok(n)
    }
}

fn min(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [a, b] = take(args)?;
    Ok(if b.as_int()? < a.as_int()? { b } else { a })
}

fn max(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [a, b] = take(args)?;
    Ok(if b.as_int()? > a.as_int()? { b } else { a })
}

fn power(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [base, exponent] = take(args)?;
    let base = base.as_int()?;
    let exponent = exponent.as_int()?;
    if exponent.is_negative() {
        return Ok(Value::err(Value::string("negative exponent")));
    }
    // 0, 1 and -1 stay small whatever the exponent, so they never run out of memory.
    if base.magnitude() <= &BigUint::from(1u32) {
        let value = match (base.sign(), exponent.is_zero(), exponent.is_even()) {
            (_, true, _) => BigInt::from(1),
            (Sign::Minus, false, false) => BigInt::from(-1),
            (Sign::Minus, false, true) => BigInt::from(1),
            _ => base.clone(),
        };
        return Ok(Value::ok(Value::int(value)));
    }
    let Some(exponent) = exponent.to_u32() else {
        return Err(Fatal::new("exponent is too large"));
    };
    Ok(Value::ok(Value::int(base.pow(exponent))))
}

fn compare(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [a, b] = take(args)?;
    Ok(Value::order(a.as_int()?.cmp(b.as_int()?)))
}

#[cfg(test)]
mod tests {
    use std::cmp::Ordering;

    use num_bigint::BigInt;

    use super::*;
    use crate::stdlib::testing::{call, int, order, string};

    fn big(text: &str) -> Value {
        Value::int(text.parse::<BigInt>().expect("valid literal"))
    }

    #[test]
    fn to_string_writes_plain_digits() {
        assert_eq!(
            call(&MODULE, "toString", vec![int(1_234_567)]),
            Ok(string("1234567"))
        );
        assert_eq!(call(&MODULE, "toString", vec![int(-42)]), Ok(string("-42")));
        assert_eq!(call(&MODULE, "toString", vec![int(0)]), Ok(string("0")));
        let huge = "123456789012345678901234567890";
        assert_eq!(call(&MODULE, "toString", vec![big(huge)]), Ok(string(huge)));
    }

    #[test]
    fn to_float_stays_finite() {
        assert_eq!(
            call(&MODULE, "toFloat", vec![int(3)]),
            Ok(Value::Float(3.0))
        );
        let huge = Value::int(BigInt::from(10).pow(400));
        assert!(call(&MODULE, "toFloat", vec![huge]).is_err());
    }

    #[test]
    fn absolute_min_max() {
        assert_eq!(call(&MODULE, "absolute", vec![int(-5)]), Ok(int(5)));
        assert_eq!(call(&MODULE, "absolute", vec![int(5)]), Ok(int(5)));
        assert_eq!(call(&MODULE, "min", vec![int(2), int(-1)]), Ok(int(-1)));
        assert_eq!(call(&MODULE, "max", vec![int(2), int(-1)]), Ok(int(2)));
    }

    #[test]
    fn power_goes_beyond_i64() {
        assert_eq!(
            call(&MODULE, "power", vec![int(2), int(100)]),
            Ok(Value::ok(big("1267650600228229401496703205376")))
        );
        assert_eq!(
            call(&MODULE, "power", vec![int(7), int(0)]),
            Ok(Value::ok(int(1)))
        );
        assert_eq!(
            call(&MODULE, "power", vec![int(2), int(-1)]),
            Ok(Value::err(string("negative exponent")))
        );
        let huge = Value::int(BigInt::from(u64::MAX));
        assert!(call(&MODULE, "power", vec![int(2), huge.clone()]).is_err());
        // 0, 1 and -1 stay small whatever the exponent: not "exponent is too large".
        let even = Value::int(BigInt::from(u64::MAX) - 1);
        for (base, exponent, expected) in [
            (1, huge.clone(), 1),
            (0, huge.clone(), 0),
            (-1, huge.clone(), -1),
            (-1, even.clone(), 1),
            (0, int(0), 1),
            (-1, int(0), 1),
        ] {
            assert_eq!(
                call(&MODULE, "power", vec![int(base), exponent]),
                Ok(Value::ok(int(expected))),
                "{base}"
            );
        }
    }

    #[test]
    fn compare_returns_order() {
        assert_eq!(
            call(&MODULE, "compare", vec![int(1), int(2)]),
            Ok(order(Ordering::Less))
        );
        assert_eq!(
            call(&MODULE, "compare", vec![int(2), int(2)]),
            Ok(order(Ordering::Equal))
        );
        assert_eq!(
            call(
                &MODULE,
                "compare",
                vec![big("99999999999999999999"), int(2)]
            ),
            Ok(order(Ordering::Greater))
        );
    }

    #[test]
    fn wrong_types_are_type_errors() {
        let error = call(&MODULE, "toString", vec![string("1")]).expect_err("type error");
        assert!(error.internal);
    }
}
