//! `duration`: an exact amount of time, in nanoseconds (decision 0017, SPEC 13.2).
//!
//! There is no `duration::days`: a calendar day is not always 24 hours, so days belong to
//! `date`. For the same reason `toString` never writes days: 36 hours is `PT36H`.

use num_bigint::{BigInt, BigUint, Sign};
use num_integer::Integer;
use num_traits::{ToPrimitive, Zero};

use super::{fields, method, native, take};
use crate::fatal::Fatal;
use crate::native::{Context, NativeModule, NativeType};
use crate::value::Value;

const TYPE: &str = "Duration";
const FIELDS: &[&str] = &["nanoseconds"];

pub static MODULE: NativeModule = NativeModule {
    name: "duration",
    functions: &[
        native("duration", "milliseconds", 1, milliseconds),
        native("duration", "seconds", 1, seconds),
        native("duration", "minutes", 1, minutes),
        native("duration", "hours", 1, hours),
        method("duration", "toString", 1, to_string),
        method("duration", "add", 2, add),
        method("duration", "compare", 2, compare),
    ],
    constants: &[],
    types: &[NativeType {
        name: TYPE,
        constructors: &[(TYPE, FIELDS)],
    }],
    tests_only: false,
};

const NANOS_PER_MILLISECOND: u64 = 1_000_000;
const NANOS_PER_SECOND: u64 = 1_000_000_000;

/// `Duration(nanoseconds: ...)`. Durations have no bounds: only adding one to an instant can
/// leave the supported years.
pub(crate) fn make(nanoseconds: BigInt) -> Value {
    Value::data(TYPE, TYPE, FIELDS, vec![Value::int(nanoseconds)])
}

/// The nanoseconds of a `Duration` value.
pub(crate) fn nanoseconds(value: &Value) -> Result<&BigInt, Fatal> {
    match fields(value, TYPE)? {
        [nanoseconds] => nanoseconds.as_int(),
        _ => Err(Fatal::type_error("a Duration has one field")),
    }
}

/// ISO 8601 with hours as the largest unit: `PT1H30M`, `PT0.5S`, `-PT2M`, `PT0S`.
pub(crate) fn format(nanoseconds: &BigInt) -> String {
    let sign = if nanoseconds.sign() == Sign::Minus {
        "-"
    } else {
        ""
    };
    let (seconds, fraction) = nanoseconds
        .magnitude()
        .div_rem(&BigUint::from(NANOS_PER_SECOND));
    let (minutes, seconds) = seconds.div_rem(&BigUint::from(60_u32));
    let (hours, minutes) = minutes.div_rem(&BigUint::from(60_u32));
    let mut text = format!("{sign}PT");
    if !hours.is_zero() {
        text.push_str(&format!("{hours}H"));
    }
    if !minutes.is_zero() {
        text.push_str(&format!("{minutes}M"));
    }
    if !seconds.is_zero() || !fraction.is_zero() || (hours.is_zero() && minutes.is_zero()) {
        let fraction = fraction.to_i32().unwrap_or(0);
        text.push_str(&format!("{seconds}{}S", super::time::fraction(fraction)));
    }
    text
}

/// A duration of `count` units of `unit` nanoseconds each.
fn of(args: Vec<Value>, unit: u64) -> Result<Value, Fatal> {
    let [count] = take(args)?;
    Ok(make(count.as_int()? * BigInt::from(unit)))
}

fn milliseconds(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    of(args, NANOS_PER_MILLISECOND)
}

fn seconds(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    of(args, NANOS_PER_SECOND)
}

fn minutes(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    of(args, 60 * NANOS_PER_SECOND)
}

fn hours(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    of(args, 3600 * NANOS_PER_SECOND)
}

fn to_string(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [duration] = take(args)?;
    Ok(Value::string(format(nanoseconds(&duration)?)))
}

fn add(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [a, b] = take(args)?;
    Ok(make(nanoseconds(&a)? + nanoseconds(&b)?))
}

fn compare(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [a, b] = take(args)?;
    Ok(Value::order(nanoseconds(&a)?.cmp(nanoseconds(&b)?)))
}

#[cfg(test)]
mod tests {
    use std::cmp::Ordering;

    use super::*;
    use crate::stdlib::testing::{call, int, string};

    fn duration(constructor: &str, count: i64) -> Value {
        call(&MODULE, constructor, vec![int(count)]).expect("a duration")
    }

    fn text(duration: Value) -> Value {
        call(&MODULE, "toString", vec![duration]).expect("a string")
    }

    #[test]
    fn constructors_count_nanoseconds() {
        assert_eq!(
            duration("milliseconds", 1).show(),
            "Duration(nanoseconds: 1_000_000)"
        );
        assert_eq!(duration("seconds", 2), make(BigInt::from(2_000_000_000)));
        assert_eq!(duration("minutes", 1), duration("seconds", 60));
        assert_eq!(duration("hours", 1), duration("minutes", 60));
        assert_eq!(
            duration("hours", -1),
            make(BigInt::from(-3_600_000_000_000_i64))
        );
        // Durations are unbounded, like `Int`.
        let long = call(&MODULE, "hours", vec![Value::int(BigInt::from(10).pow(30))]);
        assert!(long.is_ok());
    }

    #[test]
    fn strings_are_iso_8601_with_hours_as_the_largest_unit() {
        let cases = [
            (duration("minutes", 90), "PT1H30M"),
            (duration("hours", 36), "PT36H"),
            (duration("seconds", 0), "PT0S"),
            (duration("milliseconds", 500), "PT0.5S"),
            (duration("milliseconds", 1_250), "PT1.25S"),
            (duration("seconds", 3_661), "PT1H1M1S"),
            (duration("seconds", 3_601), "PT1H1S"),
            (duration("minutes", -2), "-PT2M"),
            (duration("milliseconds", -1_500), "-PT1.5S"),
            (make(BigInt::from(1)), "PT0.000000001S"),
        ];
        for (value, expected) in cases {
            assert_eq!(text(value), string(expected));
        }
    }

    #[test]
    fn add_and_compare() {
        let sum = call(
            &MODULE,
            "add",
            vec![duration("hours", 1), duration("minutes", 30)],
        );
        assert_eq!(sum, Ok(duration("minutes", 90)));
        let cmp = |a: Value, b: Value| call(&MODULE, "compare", vec![a, b]);
        assert_eq!(
            cmp(duration("minutes", 1), duration("seconds", 59)),
            Ok(Value::order(Ordering::Greater))
        );
        assert_eq!(
            cmp(duration("minutes", 1), duration("seconds", 60)),
            Ok(Value::order(Ordering::Equal))
        );
        assert_eq!(
            cmp(duration("minutes", -1), duration("seconds", 1)),
            Ok(Value::order(Ordering::Less))
        );
    }
}
