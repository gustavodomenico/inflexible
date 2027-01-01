//! `float`: 64-bit floats, never NaN or infinite (SPEC 13.2).

use num_bigint::BigInt;
use num_traits::FromPrimitive;

use super::{method, take};
use crate::fatal::Fatal;
use crate::native::{Context, NativeConstant, NativeModule};
use crate::value::{Value, format_float};

pub static MODULE: NativeModule = NativeModule {
    name: "float",
    functions: &[
        method("float", "toString", 1, to_string),
        method("float", "truncate", 1, truncate),
        method("float", "round", 1, round),
        method("float", "floor", 1, floor),
        method("float", "ceiling", 1, ceiling),
        method("float", "absolute", 1, absolute),
        method("float", "min", 2, min),
        method("float", "max", 2, max),
        method("float", "squareRoot", 1, square_root),
        method("float", "compare", 2, compare),
    ],
    constants: &[NativeConstant {
        name: "pi",
        value: pi,
    }],
    types: &[],
    tests_only: false,
};

fn pi() -> Value {
    Value::Float(std::f64::consts::PI)
}

fn to_string(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [x] = take(args)?;
    Ok(Value::string(format_float(x.as_float()?)))
}

/// Applies a rounding operation and converts the (integral) result to an `Int`.
fn rounded(args: Vec<Value>, operation: fn(f64) -> f64) -> Result<Value, Fatal> {
    let [x] = take(args)?;
    let x = operation(x.as_float()?);
    BigInt::from_f64(x)
        .map(Value::int)
        .ok_or_else(|| Fatal::new("float value cannot be converted to an integer"))
}

fn truncate(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    rounded(args, f64::trunc)
}

/// Rounds half away from zero: `2.5` gives `3`, `-2.5` gives `-3`.
fn round(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    rounded(args, f64::round)
}

fn floor(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    rounded(args, f64::floor)
}

fn ceiling(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    rounded(args, f64::ceil)
}

fn absolute(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [x] = take(args)?;
    Ok(Value::finite(x.as_float()?.abs()))
}

fn min(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [a, b] = take(args)?;
    Ok(Value::finite(a.as_float()?.min(b.as_float()?)))
}

fn max(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [a, b] = take(args)?;
    Ok(Value::finite(a.as_float()?.max(b.as_float()?)))
}

fn square_root(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [x] = take(args)?;
    let x = x.as_float()?;
    if x < 0.0 {
        return Ok(Value::err(Value::string("negative number")));
    }
    Ok(Value::ok(Value::float(x.sqrt())?))
}

/// Numeric order, the same as `<` and `>` (so `-0.0` and `0.0` are `Equal`).
fn compare(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [a, b] = take(args)?;
    let (a, b) = (a.as_float()?, b.as_float()?);
    // Floats are never NaN, so `partial_cmp` always succeeds; `total_cmp` is only a fallback.
    Ok(Value::order(
        a.partial_cmp(&b).unwrap_or_else(|| a.total_cmp(&b)),
    ))
}

#[cfg(test)]
mod tests {
    use std::cmp::Ordering;

    use super::*;
    use crate::stdlib::testing::{call, int, order, string};

    fn float(x: f64) -> Value {
        Value::Float(x)
    }

    #[test]
    fn pi_is_a_constant() {
        let constant = MODULE.constant("pi").expect("pi exists");
        assert_eq!((constant.value)(), float(std::f64::consts::PI));
    }

    #[test]
    fn to_string_always_has_a_fraction() {
        assert_eq!(
            call(&MODULE, "toString", vec![float(1.0)]),
            Ok(string("1.0"))
        );
        assert_eq!(
            call(&MODULE, "toString", vec![float(2.5)]),
            Ok(string("2.5"))
        );
        assert_eq!(
            call(&MODULE, "toString", vec![float(-0.125)]),
            Ok(string("-0.125"))
        );
    }

    #[test]
    fn rounding_returns_ints() {
        assert_eq!(call(&MODULE, "truncate", vec![float(-2.7)]), Ok(int(-2)));
        assert_eq!(call(&MODULE, "round", vec![float(2.5)]), Ok(int(3)));
        assert_eq!(call(&MODULE, "round", vec![float(-2.5)]), Ok(int(-3)));
        assert_eq!(call(&MODULE, "round", vec![float(2.4)]), Ok(int(2)));
        assert_eq!(call(&MODULE, "floor", vec![float(-2.1)]), Ok(int(-3)));
        assert_eq!(call(&MODULE, "ceiling", vec![float(2.1)]), Ok(int(3)));
        // 2^100 is exact as a float and far beyond i64.
        let huge = call(&MODULE, "floor", vec![float(2f64.powi(100))]).expect("an int");
        assert_eq!(huge, Value::int(BigInt::from(2).pow(100)));
    }

    #[test]
    fn absolute_min_max() {
        assert_eq!(call(&MODULE, "absolute", vec![float(-1.5)]), Ok(float(1.5)));
        assert_eq!(
            call(&MODULE, "min", vec![float(1.5), float(-1.0)]),
            Ok(float(-1.0))
        );
        assert_eq!(
            call(&MODULE, "max", vec![float(1.5), float(-1.0)]),
            Ok(float(1.5))
        );
    }

    #[test]
    fn square_root_rejects_negative_numbers() {
        assert_eq!(
            call(&MODULE, "squareRoot", vec![float(9.0)]),
            Ok(Value::ok(float(3.0)))
        );
        assert_eq!(
            call(&MODULE, "squareRoot", vec![float(-1.0)]),
            Ok(Value::err(string("negative number")))
        );
    }

    #[test]
    fn compare_is_numeric() {
        assert_eq!(
            call(&MODULE, "compare", vec![float(1.0), float(2.0)]),
            Ok(order(Ordering::Less))
        );
        assert_eq!(
            call(&MODULE, "compare", vec![float(-0.0), float(0.0)]),
            Ok(order(Ordering::Equal))
        );
        assert_eq!(
            call(&MODULE, "compare", vec![float(3.0), float(2.0)]),
            Ok(order(Ordering::Greater))
        );
    }

    #[test]
    fn wrong_types_are_type_errors() {
        assert!(call(&MODULE, "round", vec![int(1)]).is_err());
    }
}
