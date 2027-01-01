//! `instant`: a point on the timeline, as nanoseconds since 1970-01-01T00:00:00Z (decision
//! 0017, SPEC 13.2). Turning it into a date or a time of day always takes a `Zone`.

use jiff::Timestamp;
use jiff::civil;
use jiff::tz::Offset;
use num_bigint::BigInt;
use num_traits::ToPrimitive;

use super::{date, digits, duration, fields, method, native, out_of_range, take, time, zone};
use crate::fatal::Fatal;
use crate::native::{Context, NativeModule, NativeType};
use crate::value::Value;

const TYPE: &str = "Instant";
const FIELDS: &[&str] = &["nanoseconds"];

pub static MODULE: NativeModule = NativeModule {
    name: "instant",
    functions: &[
        native("instant", "fromString", 1, from_string),
        method("instant", "toString", 1, to_string),
        method("instant", "add", 2, add),
        method("instant", "until", 2, until),
        method("instant", "toDate", 2, to_date),
        method("instant", "toTime", 2, to_time),
        method("instant", "compare", 2, compare),
    ],
    constants: &[],
    types: &[NativeType {
        name: TYPE,
        constructors: &[(TYPE, FIELDS)],
    }],
    tests_only: false,
};

/// 0001-01-01T00:00:00Z, the first supported instant. The last one is jiff's maximum,
/// 9999-12-30T22:00:00.999999999Z, which still is a valid date in every zone.
const FIRST: Timestamp = Timestamp::constant(-62_135_596_800, 0);

/// `Instant(nanoseconds: ...)`, or the fatal "out of range" error before year 1.
pub(crate) fn make(timestamp: Timestamp) -> Result<Value, Fatal> {
    if timestamp < FIRST {
        return Err(out_of_range());
    }
    Ok(Value::data(
        TYPE,
        TYPE,
        FIELDS,
        vec![Value::int(timestamp.as_nanosecond())],
    ))
}

/// The instant `nanoseconds` after 1970-01-01T00:00:00Z, or the fatal "out of range" error.
fn from_nanoseconds(nanoseconds: &BigInt) -> Result<Value, Fatal> {
    let timestamp = nanoseconds
        .to_i128()
        .and_then(|n| Timestamp::from_nanosecond(n).ok())
        .ok_or_else(out_of_range)?;
    make(timestamp)
}

fn nanoseconds(value: &Value) -> Result<&BigInt, Fatal> {
    match fields(value, TYPE)? {
        [nanoseconds] => nanoseconds.as_int(),
        _ => Err(Fatal::type_error("an Instant has one field")),
    }
}

/// The timestamp that an `Instant` value holds.
pub(crate) fn read(value: &Value) -> Result<Timestamp, Fatal> {
    nanoseconds(value)?
        .to_i128()
        .and_then(|n| Timestamp::from_nanosecond(n).ok())
        .ok_or_else(|| Fatal::type_error("an Instant value is out of range"))
}

/// `2026-12-30T12:05:00Z`: always in UTC, with a fraction of a second only when there is one.
fn format(timestamp: Timestamp) -> String {
    let utc = Offset::UTC.to_datetime(timestamp);
    format!("{}T{}Z", date::format(utc.date()), time::format(utc.time()))
}

/// Reads `YYYY-MM-DDTHH:MM:SS[.fraction]` followed by `Z` or an offset `±HH:MM`.
fn parse(text: &str) -> Result<Timestamp, String> {
    let shape = || {
        format!(
            "\"{text}\" is not a valid instant: expected YYYY-MM-DDTHH:MM:SS followed by Z or an offset such as -03:00"
        )
    };
    let invalid = |reason: String| format!("\"{text}\" is not a valid instant: {reason}");
    // Every separator checked below is ASCII, so the slices fall on character boundaries.
    let bytes = text.as_bytes();
    if bytes.len() < 20 || bytes[10] != b'T' {
        return Err(shape());
    }
    let [year, month, day] = date::parse(&text[..10]).ok_or_else(shape)?;
    let rest = &text[11..];
    let (clock, offset_seconds) = if let Some(clock) = rest.strip_suffix('Z') {
        (clock, 0)
    } else {
        let at = rest.len().checked_sub(6).ok_or_else(shape)?;
        let offset = &rest.as_bytes()[at..];
        let sign = match offset[0] {
            b'+' => 1,
            b'-' => -1,
            _ => return Err(shape()),
        };
        if offset[3] != b':' {
            return Err(shape());
        }
        let hours = digits(&rest[at + 1..at + 3]).ok_or_else(shape)?;
        let minutes = digits(&rest[at + 4..]).ok_or_else(shape)?;
        let (hours, minutes) = (hours.to_i32().unwrap_or(99), minutes.to_i32().unwrap_or(99));
        if hours > 23 || minutes > 59 {
            return Err(invalid(format!(
                "the offset must be between -23:59 and +23:59, found {}",
                &rest[at..]
            )));
        }
        (&rest[..at], sign * (hours * 3600 + minutes * 60))
    };
    let ([hour, minute, second], nanosecond) = time::parse(clock).ok_or_else(shape)?;
    let local = civil::DateTime::from_parts(
        date::validate(&year, &month, &day).map_err(invalid)?,
        time::validate(&hour, &minute, &second, nanosecond).map_err(invalid)?,
    );
    let offset =
        Offset::from_seconds(offset_seconds).map_err(|error| invalid(error.to_string()))?;
    match offset.to_timestamp(local) {
        Ok(timestamp) if timestamp >= FIRST => Ok(timestamp),
        _ => Err(invalid("years go from 1 to 9999".to_string())),
    }
}

fn from_string(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [text] = take(args)?;
    Ok(match parse(text.as_str()?) {
        Ok(timestamp) => Value::ok(make(timestamp)?),
        Err(message) => Value::err(Value::string(message)),
    })
}

fn to_string(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [instant] = take(args)?;
    Ok(Value::string(format(read(&instant)?)))
}

fn add(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [instant, amount] = take(args)?;
    from_nanoseconds(&(nanoseconds(&instant)? + duration::nanoseconds(&amount)?))
}

/// The duration from the receiver to `other`: negative when `other` comes first.
fn until(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [from, to] = take(args)?;
    Ok(duration::make(nanoseconds(&to)? - nanoseconds(&from)?))
}

/// The date on the calendar in `zone` at the instant.
fn to_date(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [instant, zone] = take(args)?;
    let local = zone::read(&zone)?.to_datetime(read(&instant)?);
    date::make(local.date())
}

/// The time on the wall clock in `zone` at the instant.
fn to_time(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [instant, zone] = take(args)?;
    let local = zone::read(&zone)?.to_datetime(read(&instant)?);
    Ok(time::make(local.time()))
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

    fn instant(text: &str) -> Value {
        let result = call(&MODULE, "fromString", vec![string(text)]).expect("a result");
        match result.as_result().expect("a Result") {
            Ok(instant) => instant.clone(),
            Err(message) => panic!("{text}: {}", message.show()),
        }
    }

    fn parse_error(text: &str) -> String {
        let result = call(&MODULE, "fromString", vec![string(text)]).expect("a result");
        match result.as_result().expect("a Result") {
            Ok(instant) => panic!("{text} parsed as {}", instant.show()),
            Err(message) => message.as_str().unwrap().to_string(),
        }
    }

    fn text(instant: Value) -> String {
        let shown = call(&MODULE, "toString", vec![instant]).expect("a string");
        shown.as_str().unwrap().to_string()
    }

    fn zone(name: &str) -> Value {
        zone::make(&zone::lookup(name).expect("a known zone"), name)
    }

    fn seconds(n: i64) -> Value {
        duration::make(BigInt::from(n) * 1_000_000_000)
    }

    #[test]
    fn nanoseconds_count_from_1970_in_utc() {
        assert_eq!(
            instant("1970-01-01T00:00:00Z").show(),
            "Instant(nanoseconds: 0)"
        );
        assert_eq!(
            instant("2000-01-01T00:00:00Z"),
            make(crate::host::FIXED_NOW).unwrap()
        );
        assert_eq!(
            instant("1969-12-31T23:59:59.5Z").show(),
            "Instant(nanoseconds: -500_000_000)"
        );
    }

    #[test]
    fn strings_round_trip_in_utc() {
        for form in [
            "2026-12-30T12:05:00Z",
            "2026-12-30T12:05:00.5Z",
            "2026-12-30T12:05:00.123456789Z",
            "0001-01-01T00:00:00Z",
            "9999-12-30T22:00:00.999999999Z",
        ] {
            assert_eq!(text(instant(form)), form);
        }
    }

    #[test]
    fn offsets_are_read_and_written_as_utc() {
        assert_eq!(
            text(instant("2026-12-30T10:05:00-03:00")),
            "2026-12-30T13:05:00Z"
        );
        assert_eq!(
            text(instant("2026-12-31T01:30:00.25+05:30")),
            "2026-12-30T20:00:00.25Z"
        );
        assert_eq!(
            instant("2026-12-30T13:05:00+00:00"),
            instant("2026-12-30T13:05:00Z")
        );
        assert_eq!(
            text(instant("2026-12-31T22:00:00-03:00")),
            "2027-01-01T01:00:00Z"
        );
    }

    #[test]
    fn from_string_explains_what_is_wrong() {
        let shape = "expected YYYY-MM-DDTHH:MM:SS followed by Z or an offset such as -03:00";
        for bad in [
            "2026-12-30",
            "2026-12-30T12:05:00",
            "2026-12-30 12:05:00Z",
            "2026-12-30t12:05:00Z",
            "2026-12-30T12:05Z",
            "2026-12-30T12:05:00z",
            "2026-12-30T12:05:00-0300",
            "2026-12-30T12:05:00-03",
            "2026-12-30T12:05:00[America/New_York]",
            "2026-12-30T12:05:00.Z",
            "",
            "2026-12-30T12:05:00éZ",
        ] {
            assert_eq!(
                parse_error(bad),
                format!("\"{bad}\" is not a valid instant: {shape}"),
                "{bad}"
            );
        }
        assert_eq!(
            parse_error("2026-02-30T12:05:00Z"),
            "\"2026-02-30T12:05:00Z\" is not a valid instant: day must be between 1 and 28 in 2026-02, found 30"
        );
        assert_eq!(
            parse_error("2026-12-30T24:00:00Z"),
            "\"2026-12-30T24:00:00Z\" is not a valid instant: hour must be between 0 and 23, found 24"
        );
        assert_eq!(
            parse_error("2026-12-30T12:00:00+24:00"),
            "\"2026-12-30T12:00:00+24:00\" is not a valid instant: the offset must be between -23:59 and +23:59, found +24:00"
        );
        assert_eq!(
            parse_error("0001-01-01T00:00:00+01:00"),
            "\"0001-01-01T00:00:00+01:00\" is not a valid instant: years go from 1 to 9999"
        );
    }

    #[test]
    fn add_and_until_are_exact() {
        let start = instant("2026-12-30T23:59:30Z");
        let later = call(&MODULE, "add", vec![start.clone(), seconds(45)]).unwrap();
        assert_eq!(text(later.clone()), "2026-12-31T00:00:15Z");
        assert_eq!(
            call(&MODULE, "until", vec![start.clone(), later.clone()]),
            Ok(seconds(45))
        );
        assert_eq!(call(&MODULE, "until", vec![later, start]), Ok(seconds(-45)));
    }

    #[test]
    fn add_out_of_range_is_fatal() {
        let fatal = Fatal::new("date out of range: years go from 1 to 9999");
        let first = instant("0001-01-01T00:00:00Z");
        assert_eq!(
            call(&MODULE, "add", vec![first.clone(), seconds(-1)]),
            Err(fatal.clone())
        );
        let last = instant("9999-12-30T22:00:00Z");
        assert_eq!(
            call(&MODULE, "add", vec![last, seconds(3600)]),
            Err(fatal.clone())
        );
        let huge = duration::make(BigInt::from(10).pow(40));
        assert_eq!(call(&MODULE, "add", vec![first, huge]), Err(fatal));
    }

    #[test]
    fn to_date_and_to_time_need_a_zone() {
        let moment = instant("2026-12-31T01:30:00Z");
        let date_in = |name: &str| {
            let value = call(&MODULE, "toDate", vec![moment.clone(), zone(name)]).unwrap();
            date::format(date::read(&value).unwrap())
        };
        let time_in = |name: &str| {
            let value = call(&MODULE, "toTime", vec![moment.clone(), zone(name)]).unwrap();
            time::format(time::read(&value).unwrap())
        };
        assert_eq!(date_in("UTC"), "2026-12-31");
        assert_eq!(time_in("UTC"), "01:30:00");
        assert_eq!(date_in("America/Sao_Paulo"), "2026-12-30");
        assert_eq!(time_in("America/Sao_Paulo"), "22:30:00");
        assert_eq!(date_in("Asia/Tokyo"), "2026-12-31");
        assert_eq!(time_in("Asia/Tokyo"), "10:30:00");
        // New York observes daylight saving time: UTC-4 in July, UTC-5 in December.
        let summer = instant("2026-07-01T12:00:00Z");
        let local = call(&MODULE, "toTime", vec![summer, zone("America/New_York")]).unwrap();
        assert_eq!(time::format(time::read(&local).unwrap()), "08:00:00");
        assert_eq!(time_in("America/New_York"), "20:30:00");
    }

    #[test]
    fn to_date_before_year_1_is_fatal() {
        let first = instant("0001-01-01T00:00:00Z");
        assert_eq!(
            call(&MODULE, "toDate", vec![first, zone("America/Sao_Paulo")]),
            Err(Fatal::new("date out of range: years go from 1 to 9999"))
        );
    }

    #[test]
    fn the_range_of_instants_ends_where_the_timestamps_of_jiff_end() {
        // The first instant is 0001-01-01T00:00:00Z; the last is 9999-12-30T22:00:00.999999999Z
        // (SPEC 7.3, 13.2), which is still a date of year 9999 in every zone. Both are valid and
        // one nanosecond beyond either is not.
        for edge in ["0001-01-01T00:00:00Z", "9999-12-30T22:00:00.999999999Z"] {
            assert_eq!(text(instant(edge)), edge);
        }
        assert_eq!(
            parse_error("0000-12-31T23:59:59.999999999Z"),
            "\"0000-12-31T23:59:59.999999999Z\" is not a valid instant: year must be between 1 and 9999, found 0"
        );
        for text in [
            "0001-01-01T00:00:00+01:00",
            "9999-12-30T22:00:01Z",
            "9999-12-30T23:00:01+01:00",
            "9999-12-31T00:00:00Z",
        ] {
            assert_eq!(
                parse_error(text),
                format!("\"{text}\" is not a valid instant: years go from 1 to 9999"),
                "{text}"
            );
        }
        // At the upper edge, even the zone farthest ahead still gives a date of year 9999.
        let last = instant("9999-12-30T22:00:00.999999999Z");
        let value = call(&MODULE, "toDate", vec![last, zone("Pacific/Kiritimati")]).unwrap();
        assert_eq!(date::format(date::read(&value).unwrap()), "9999-12-31");
    }

    #[test]
    fn compare_orders_instants() {
        let cmp = |a: &str, b: &str| call(&MODULE, "compare", vec![instant(a), instant(b)]);
        assert_eq!(
            cmp("2026-12-30T10:05:00-03:00", "2026-12-30T13:05:00Z"),
            Ok(Value::order(Ordering::Equal))
        );
        assert_eq!(
            cmp("2026-12-30T10:05:00Z", "2026-12-30T10:05:00-03:00"),
            Ok(Value::order(Ordering::Less))
        );
        assert_eq!(
            cmp("2026-12-30T10:05:00.5Z", "2026-12-30T10:05:00Z"),
            Ok(Value::order(Ordering::Greater))
        );
        assert!(call(&MODULE, "compare", vec![int(1), int(2)]).is_err());
    }
}
