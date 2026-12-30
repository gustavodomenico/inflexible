//! `time`: a time of day with no date and no time zone, to the nanosecond (decision 0017,
//! SPEC 13.2).

use jiff::civil;
use num_bigint::BigInt;
use num_traits::ToPrimitive;

use super::{digits, fields, method, native, small, take};
use crate::fatal::Fatal;
use crate::native::{Context, NativeModule, NativeType};
use crate::value::Value;

const TYPE: &str = "Time";
const FIELDS: &[&str] = &["hour", "minute", "second", "nanosecond"];

pub static MODULE: NativeModule = NativeModule {
    name: "time",
    functions: &[
        native("time", "new", 3, new),
        native("time", "fromString", 1, from_string),
        method("time", "toString", 1, to_string),
        method("time", "compare", 2, compare),
    ],
    constants: &[],
    types: &[NativeType {
        name: TYPE,
        constructors: &[(TYPE, FIELDS)],
    }],
    tests_only: false,
};

/// `Time(hour: ..., minute: ..., second: ..., nanosecond: ...)`.
pub(crate) fn make(time: civil::Time) -> Value {
    Value::data(
        TYPE,
        TYPE,
        FIELDS,
        vec![
            Value::int(time.hour()),
            Value::int(time.minute()),
            Value::int(time.second()),
            Value::int(time.subsec_nanosecond()),
        ],
    )
}

/// The time that a `Time` value holds.
pub(crate) fn read(value: &Value) -> Result<civil::Time, Fatal> {
    let [hour, minute, second, nanosecond] = fields(value, TYPE)? else {
        return Err(Fatal::type_error("a Time has four fields"));
    };
    civil::Time::new(
        small(hour)?,
        small(minute)?,
        small(second)?,
        small(nanosecond)?,
    )
    .map_err(|_| Fatal::type_error("a Time value holds an invalid time"))
}

/// Checks the parts of a time, with a message that names the part that is wrong. There is no
/// second 60: leap seconds do not exist (decision 0017).
pub(crate) fn validate(
    hour: &BigInt,
    minute: &BigInt,
    second: &BigInt,
    nanosecond: i32,
) -> Result<civil::Time, String> {
    let part = |value: &BigInt, name: &str, last: i8| {
        value
            .to_i8()
            .filter(|n| (0..=last).contains(n))
            .ok_or_else(|| format!("{name} must be between 0 and {last}, found {value}"))
    };
    let hour = part(hour, "hour", 23)?;
    let minute = part(minute, "minute", 59)?;
    let second = part(second, "second", 59)?;
    civil::Time::new(hour, minute, second, nanosecond).map_err(|error| error.to_string())
}

/// The parts of `HH:MM:SS` with an optional fraction of 1 to 9 digits (`09:30:00.25`), not
/// validated yet; `None` for any other shape.
pub(crate) fn parse(text: &str) -> Option<([BigInt; 3], i32)> {
    let bytes = text.as_bytes();
    // `HH:MM:SS` is ASCII, so the slices below fall on character boundaries.
    if bytes.len() < 8 || !bytes[..8].is_ascii() || bytes[2] != b':' || bytes[5] != b':' {
        return None;
    }
    let parts = [
        digits(&text[0..2])?,
        digits(&text[3..5])?,
        digits(&text[6..8])?,
    ];
    let nanosecond = match &text[8..] {
        "" => 0,
        rest => {
            let fraction = rest.strip_prefix('.')?;
            if fraction.len() > 9 {
                return None;
            }
            let value = digits(fraction)?.to_i32()?;
            value * 10_i32.pow(9 - fraction.len() as u32)
        }
    };
    Some((parts, nanosecond))
}

/// `HH:MM:SS` (ISO 8601), followed by the fraction of a second without trailing zeros when
/// there is one: `09:30:00`, `09:30:00.25`.
pub(crate) fn format(time: civil::Time) -> String {
    let mut text = format!(
        "{:02}:{:02}:{:02}",
        time.hour(),
        time.minute(),
        time.second()
    );
    text.push_str(&fraction(time.subsec_nanosecond()));
    text
}

/// `.25` for 250 000 000 nanoseconds; empty for 0.
pub(crate) fn fraction(nanosecond: i32) -> String {
    if nanosecond == 0 {
        return String::new();
    }
    let digits = format!("{nanosecond:09}");
    format!(".{}", digits.trim_end_matches('0'))
}

/// `time::new(hour, minute, second)`: `Ok(Time)`, or `Err` naming the part out of range.
fn new(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [hour, minute, second] = take(args)?;
    Ok(
        match validate(hour.as_int()?, minute.as_int()?, second.as_int()?, 0) {
            Ok(time) => Value::ok(make(time)),
            Err(message) => Value::err(Value::string(message)),
        },
    )
}

fn from_string(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [text] = take(args)?;
    let text = text.as_str()?;
    let result = match parse(text) {
        None => Err(format!("\"{text}\" is not a valid time: expected HH:MM:SS")),
        Some(([hour, minute, second], nanosecond)) => validate(&hour, &minute, &second, nanosecond)
            .map_err(|reason| format!("\"{text}\" is not a valid time: {reason}")),
    };
    Ok(match result {
        Ok(time) => Value::ok(make(time)),
        Err(message) => Value::err(Value::string(message)),
    })
}

fn to_string(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [time] = take(args)?;
    Ok(Value::string(format(read(&time)?)))
}

fn compare(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [a, b] = take(args)?;
    Ok(Value::order(read(&a)?.cmp(&read(&b)?)))
}

#[cfg(test)]
mod tests {
    use std::cmp::Ordering;

    use super::*;
    use crate::stdlib::testing::{call, int, string};

    fn new_time(hour: i64, minute: i64, second: i64) -> Value {
        call(&MODULE, "new", vec![int(hour), int(minute), int(second)]).expect("a result")
    }

    fn parse_text(text: &str) -> Result<Value, String> {
        let result = call(&MODULE, "fromString", vec![string(text)]).expect("a result");
        match result.as_result().expect("a Result") {
            Ok(time) => Ok(time.clone()),
            Err(message) => Err(message.as_str().expect("a message").to_string()),
        }
    }

    fn text(time: Value) -> String {
        call(&MODULE, "toString", vec![time])
            .expect("a string")
            .as_str()
            .expect("a string")
            .to_string()
    }

    #[test]
    fn new_validates_every_part() {
        let time = new_time(9, 30, 0);
        let time = time.as_result().expect("a Result").expect("a time").clone();
        assert_eq!(
            time.show(),
            "Time(hour: 9, minute: 30, second: 0, nanosecond: 0)"
        );
        assert_eq!(text(time), "09:30:00");
        let error = |time: Value| time.as_result().unwrap().unwrap_err().clone();
        assert_eq!(
            error(new_time(24, 0, 0)),
            string("hour must be between 0 and 23, found 24")
        );
        assert_eq!(
            error(new_time(12, 60, 0)),
            string("minute must be between 0 and 59, found 60")
        );
        assert_eq!(
            error(new_time(12, 0, 60)),
            string("second must be between 0 and 59, found 60")
        );
        assert_eq!(
            error(new_time(-1, 0, 0)),
            string("hour must be between 0 and 23, found -1")
        );
        assert!(new_time(23, 59, 59).as_result().unwrap().is_ok());
    }

    #[test]
    fn strings_round_trip_with_fractions() {
        for text_form in [
            "09:30:00",
            "00:00:00",
            "23:59:59",
            "12:05:00.5",
            "12:05:00.25",
            "12:05:00.000000001",
            "12:05:00.123456789",
        ] {
            let time = parse_text(text_form).expect("a time");
            assert_eq!(text(time), text_form);
        }
        // Trailing zeros are accepted but not written back.
        assert_eq!(text(parse_text("12:05:00.500").unwrap()), "12:05:00.5");
        assert_eq!(text(parse_text("12:05:00.000").unwrap()), "12:05:00");
        let time = parse_text("12:05:00.25").unwrap();
        assert_eq!(
            time.show(),
            "Time(hour: 12, minute: 5, second: 0, nanosecond: 250_000_000)"
        );
    }

    #[test]
    fn from_string_explains_what_is_wrong() {
        assert_eq!(
            parse_text("25:00:00"),
            Err("\"25:00:00\" is not a valid time: hour must be between 0 and 23, found 25".into())
        );
        assert_eq!(
            parse_text("23:59:60"),
            Err(
                "\"23:59:60\" is not a valid time: second must be between 0 and 59, found 60"
                    .into()
            )
        );
        for bad in [
            "9:30:00",
            "09:30",
            "09:30:00.",
            "09:30:00.1234567890",
            "09:30:00Z",
            "09:30:00,5",
            "T09:30:00",
            "",
            "09h30m00",
            "09:30:0é",
        ] {
            assert_eq!(
                parse_text(bad),
                Err(format!("\"{bad}\" is not a valid time: expected HH:MM:SS")),
                "{bad}"
            );
        }
    }

    #[test]
    fn compare_orders_times() {
        let at = |text: &str| parse_text(text).unwrap();
        let cmp = |a: Value, b: Value| call(&MODULE, "compare", vec![a, b]);
        assert_eq!(
            cmp(at("09:30:00"), at("10:00:00")),
            Ok(Value::order(Ordering::Less))
        );
        assert_eq!(
            cmp(at("09:30:00.5"), at("09:30:00.25")),
            Ok(Value::order(Ordering::Greater))
        );
        assert_eq!(
            cmp(at("09:30:00"), at("09:30:00.0")),
            Ok(Value::order(Ordering::Equal))
        );
    }
}
