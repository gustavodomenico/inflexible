//! `date`: a calendar date with no time zone, in the proleptic Gregorian calendar, years 1 to
//! 9999 (decision 0017, SPEC 13.2).

use jiff::Span;
use jiff::civil;
use num_bigint::BigInt;
use num_traits::ToPrimitive;

use super::{
    digits, fields, instant, method, native, out_of_range, small, take, time, weekday, zone,
};
use crate::fatal::Fatal;
use crate::native::{Context, NativeModule, NativeType};
use crate::value::Value;

const TYPE: &str = "Date";
const FIELDS: &[&str] = &["year", "month", "day"];

pub static MODULE: NativeModule = NativeModule {
    name: "date",
    functions: &[
        native("date", "new", 3, new),
        native("date", "fromString", 1, from_string),
        method("date", "toString", 1, to_string),
        method("date", "addDays", 2, add_days),
        method("date", "addMonths", 2, add_months),
        method("date", "daysUntil", 2, days_until),
        method("date", "weekday", 1, weekday),
        method("date", "at", 3, at),
        method("date", "compare", 2, compare),
    ],
    constants: &[],
    types: &[NativeType {
        name: TYPE,
        constructors: &[(TYPE, FIELDS)],
    }],
    tests_only: false,
};

/// `Date(year: ..., month: ..., day: ...)`, or the fatal "out of range" error when the year is
/// not between 1 and 9999 (jiff goes down to -9999).
pub(crate) fn make(date: civil::Date) -> Result<Value, Fatal> {
    if !(1..=9999).contains(&date.year()) {
        return Err(out_of_range());
    }
    Ok(Value::data(
        TYPE,
        TYPE,
        FIELDS,
        vec![
            Value::int(date.year()),
            Value::int(date.month()),
            Value::int(date.day()),
        ],
    ))
}

/// The date that a `Date` value holds.
pub(crate) fn read(value: &Value) -> Result<civil::Date, Fatal> {
    let [year, month, day] = fields(value, TYPE)? else {
        return Err(Fatal::type_error("a Date has three fields"));
    };
    civil::Date::new(small(year)?, small(month)?, small(day)?)
        .map_err(|_| Fatal::type_error("a Date value holds an invalid date"))
}

/// Checks the parts of a date, with a message that names the part that is wrong.
pub(crate) fn validate(year: &BigInt, month: &BigInt, day: &BigInt) -> Result<civil::Date, String> {
    let checked_year = year
        .to_i16()
        .filter(|year| (1..=9999).contains(year))
        .ok_or_else(|| format!("year must be between 1 and 9999, found {year}"))?;
    let checked_month = month
        .to_i8()
        .filter(|month| (1..=12).contains(month))
        .ok_or_else(|| format!("month must be between 1 and 12, found {month}"))?;
    let last = civil::Date::new(checked_year, checked_month, 1)
        .map_err(|error| error.to_string())?
        .days_in_month();
    let checked_day = day
        .to_i8()
        .filter(|day| (1..=last).contains(day))
        .ok_or_else(|| {
            format!(
                "day must be between 1 and {last} in {checked_year:04}-{checked_month:02}, found {day}"
            )
        })?;
    civil::Date::new(checked_year, checked_month, checked_day).map_err(|error| error.to_string())
}

/// The year, month and day of `YYYY-MM-DD`, not validated yet; `None` for any other shape.
pub(crate) fn parse(text: &str) -> Option<[BigInt; 3]> {
    let bytes = text.as_bytes();
    // The separators are ASCII, so the slices below fall on character boundaries.
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return None;
    }
    Some([
        digits(&text[0..4])?,
        digits(&text[5..7])?,
        digits(&text[8..10])?,
    ])
}

/// `YYYY-MM-DD` (ISO 8601).
pub(crate) fn format(date: civil::Date) -> String {
    format!("{:04}-{:02}-{:02}", date.year(), date.month(), date.day())
}

/// `date::new(year, month, day)`: `Ok(Date)`, or `Err` naming the part out of range.
fn new(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [year, month, day] = take(args)?;
    match validate(year.as_int()?, month.as_int()?, day.as_int()?) {
        Ok(date) => Ok(Value::ok(make(date)?)),
        Err(message) => Ok(Value::err(Value::string(message))),
    }
}

fn from_string(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [text] = take(args)?;
    let text = text.as_str()?;
    let result = match parse(text) {
        None => Err(format!(
            "\"{text}\" is not a valid date: expected YYYY-MM-DD"
        )),
        Some([year, month, day]) => validate(&year, &month, &day)
            .map_err(|reason| format!("\"{text}\" is not a valid date: {reason}")),
    };
    match result {
        Ok(date) => Ok(Value::ok(make(date)?)),
        Err(message) => Ok(Value::err(Value::string(message))),
    }
}

fn to_string(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [date] = take(args)?;
    Ok(Value::string(format(read(&date)?)))
}

/// Adds a span of days or months; jiff clamps the day to the end of the month for months.
fn add(date: &Value, span: Option<Span>) -> Result<Value, Fatal> {
    let date = read(date)?;
    // A count jiff cannot hold is already far outside years 1 to 9999.
    let span = span.ok_or_else(out_of_range)?;
    make(date.checked_add(span).map_err(|_| out_of_range())?)
}

fn add_days(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [date, days] = take(args)?;
    let span = days
        .as_int()?
        .to_i64()
        .and_then(|days| Span::new().try_days(days).ok());
    add(&date, span)
}

fn add_months(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [date, months] = take(args)?;
    let span = months
        .as_int()?
        .to_i64()
        .and_then(|months| Span::new().try_months(months).ok());
    add(&date, span)
}

/// The number of days from the receiver to `other`: negative when `other` comes first.
fn days_until(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [from, to] = take(args)?;
    let span = read(&from)?
        .until(read(&to)?)
        .map_err(|error| Fatal::type_error(error.to_string()))?;
    Ok(Value::int(span.get_days()))
}

fn weekday(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [date] = take(args)?;
    Ok(weekday::make(read(&date)?.weekday()))
}

/// The instant when the wall clock in `zone` shows `time` on the receiver. A time skipped by a
/// daylight saving change moves forward by the length of the gap, and a time that happens twice
/// is the earlier one: jiff's "compatible" disambiguation, the same as JavaScript's Temporal.
fn at(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [date, time, zone] = take(args)?;
    let local = read(&date)?.to_datetime(time::read(&time)?);
    let instant = zone::read(&zone)?
        .to_ambiguous_zoned(local)
        .compatible()
        .map_err(|_| out_of_range())?;
    instant::make(instant.timestamp())
}

fn compare(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [a, b] = take(args)?;
    Ok(Value::order(read(&a)?.cmp(&read(&b)?)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stdlib::testing::{call, int, string};

    fn date(year: i16, month: i8, day: i8) -> Value {
        make(civil::date(year, month, day)).expect("a date in range")
    }

    fn new_date(year: i64, month: i64, day: i64) -> Value {
        call(&MODULE, "new", vec![int(year), int(month), int(day)]).expect("a result")
    }

    fn method(name: &str, args: Vec<Value>) -> Result<Value, Fatal> {
        call(&MODULE, name, args)
    }

    fn shown(name: &str, args: Vec<Value>) -> String {
        let value = method(name, args).expect("a value");
        method("toString", vec![value])
            .expect("a string")
            .as_str()
            .expect("a string")
            .to_string()
    }

    fn error(result: Value) -> String {
        match result.as_result().expect("a Result") {
            Err(message) => message.as_str().expect("a message").to_string(),
            Ok(value) => panic!("expected an error, found {}", value.show()),
        }
    }

    #[test]
    fn new_validates_every_part() {
        assert_eq!(
            new_date(2026, 12, 30),
            Value::ok(date(2026, 12, 30)),
            "valid"
        );
        assert_eq!(
            date(2026, 12, 30).show(),
            "Date(year: 2026, month: 12, day: 30)"
        );
        assert_eq!(
            error(new_date(2026, 13, 1)),
            "month must be between 1 and 12, found 13"
        );
        assert_eq!(
            error(new_date(2026, 0, 1)),
            "month must be between 1 and 12, found 0"
        );
        assert_eq!(
            error(new_date(0, 1, 1)),
            "year must be between 1 and 9999, found 0"
        );
        assert_eq!(
            error(new_date(10_000, 1, 1)),
            "year must be between 1 and 9999, found 10000"
        );
        assert_eq!(
            error(new_date(2026, 2, 29)),
            "day must be between 1 and 28 in 2026-02, found 29"
        );
        assert_eq!(new_date(2028, 2, 29), Value::ok(date(2028, 2, 29)));
        assert_eq!(
            error(new_date(2026, 4, 31)),
            "day must be between 1 and 30 in 2026-04, found 31"
        );
        assert_eq!(
            error(new_date(2026, 1, 0)),
            "day must be between 1 and 31 in 2026-01, found 0"
        );
    }

    #[test]
    fn leap_years_follow_the_gregorian_rules() {
        assert_eq!(new_date(2024, 2, 29), Value::ok(date(2024, 2, 29)));
        assert_eq!(new_date(2000, 2, 29), Value::ok(date(2000, 2, 29)));
        assert!(error(new_date(1900, 2, 29)).contains("between 1 and 28"));
        assert!(error(new_date(2100, 2, 29)).contains("between 1 and 28"));
    }

    #[test]
    fn strings_are_iso_8601() {
        assert_eq!(
            shown("addDays", vec![date(2026, 12, 30), int(0)]),
            "2026-12-30"
        );
        assert_eq!(shown("addDays", vec![date(1, 1, 1), int(0)]), "0001-01-01");
        for text in ["2026-12-30", "0001-01-01", "9999-12-31", "2028-02-29"] {
            let parsed = call(&MODULE, "fromString", vec![string(text)]).expect("a result");
            let parsed = parsed
                .as_result()
                .expect("a Result")
                .expect("a date")
                .clone();
            let back = method("toString", vec![parsed]).expect("a string");
            assert_eq!(back, string(text));
        }
    }

    #[test]
    fn from_string_explains_what_is_wrong() {
        let parse = |text: &str| error(call(&MODULE, "fromString", vec![string(text)]).unwrap());
        assert_eq!(
            parse("2026-02-30"),
            "\"2026-02-30\" is not a valid date: day must be between 1 and 28 in 2026-02, found 30"
        );
        assert_eq!(
            parse("30/12/2026"),
            "\"30/12/2026\" is not a valid date: expected YYYY-MM-DD"
        );
        for text in [
            "2026-1-30",
            "2026-12-30T10:00:00",
            " 2026-12-30",
            "+2026-12-30",
            "2026-12-3a",
            "20261230",
            "",
            "2026-1é-30",
        ] {
            assert!(parse(text).ends_with("expected YYYY-MM-DD"), "{text}");
        }
        assert!(parse("0000-01-01").contains("year must be between 1 and 9999"));
        assert!(parse("2026-13-01").contains("month must be between 1 and 12, found 13"));
    }

    #[test]
    fn add_days_crosses_months_and_years() {
        assert_eq!(
            shown("addDays", vec![date(2026, 12, 30), int(2)]),
            "2027-01-01"
        );
        assert_eq!(
            shown("addDays", vec![date(2028, 2, 28), int(1)]),
            "2028-02-29"
        );
        assert_eq!(
            shown("addDays", vec![date(2026, 2, 28), int(1)]),
            "2026-03-01"
        );
        assert_eq!(
            shown("addDays", vec![date(2026, 3, 1), int(-1)]),
            "2026-02-28"
        );
        assert_eq!(
            shown("addDays", vec![date(2026, 1, 1), int(365)]),
            "2027-01-01"
        );
    }

    #[test]
    fn add_months_clamps_to_the_last_day() {
        assert_eq!(
            shown("addMonths", vec![date(2026, 1, 31), int(1)]),
            "2026-02-28"
        );
        assert_eq!(
            shown("addMonths", vec![date(2028, 1, 31), int(1)]),
            "2028-02-29"
        );
        assert_eq!(
            shown("addMonths", vec![date(2028, 2, 29), int(12)]),
            "2029-02-28"
        );
        assert_eq!(
            shown("addMonths", vec![date(2026, 3, 31), int(-1)]),
            "2026-02-28"
        );
        assert_eq!(
            shown("addMonths", vec![date(2026, 8, 31), int(1)]),
            "2026-09-30"
        );
        assert_eq!(
            shown("addMonths", vec![date(2026, 12, 15), int(1)]),
            "2027-01-15"
        );
        assert_eq!(
            shown("addMonths", vec![date(2026, 12, 15), int(-24)]),
            "2024-12-15"
        );
    }

    #[test]
    fn leaving_years_1_to_9999_is_fatal() {
        let fatal = Fatal::new("date out of range: years go from 1 to 9999");
        assert_eq!(
            method("addDays", vec![date(9999, 12, 31), int(1)]),
            Err(fatal.clone())
        );
        assert_eq!(
            method("addDays", vec![date(1, 1, 1), int(-1)]),
            Err(fatal.clone())
        );
        assert_eq!(
            method("addMonths", vec![date(9999, 12, 1), int(1)]),
            Err(fatal.clone())
        );
        assert_eq!(
            method("addMonths", vec![date(1, 1, 1), int(-1)]),
            Err(fatal.clone())
        );
        let huge = Value::int(BigInt::from(10).pow(30));
        assert_eq!(
            method("addDays", vec![date(2026, 1, 1), huge.clone()]),
            Err(fatal.clone())
        );
        assert_eq!(
            method("addMonths", vec![date(2026, 1, 1), huge]),
            Err(fatal.clone())
        );
        assert_eq!(
            method("addDays", vec![date(2026, 1, 1), int(10_000_000)]),
            Err(fatal)
        );
        assert!(
            !method("addDays", vec![date(1, 1, 1), int(-1)])
                .unwrap_err()
                .internal
        );
    }

    #[test]
    fn days_until_counts_across_years() {
        let days = |a: Value, b: Value| method("daysUntil", vec![a, b]);
        assert_eq!(days(date(2026, 12, 30), date(2027, 1, 1)), Ok(int(2)));
        assert_eq!(days(date(2027, 1, 1), date(2026, 12, 30)), Ok(int(-2)));
        assert_eq!(days(date(2026, 1, 1), date(2026, 1, 1)), Ok(int(0)));
        assert_eq!(days(date(2024, 1, 1), date(2025, 1, 1)), Ok(int(366)));
        assert_eq!(days(date(2000, 1, 1), date(2026, 12, 30)), Ok(int(9860)));
        assert_eq!(days(date(1, 1, 1), date(9999, 12, 31)), Ok(int(3_652_058)));
    }

    #[test]
    fn weekdays() {
        let day = |d: Value| method("weekday", vec![d]).expect("a weekday").show();
        assert_eq!(day(date(2026, 12, 30)), "Wednesday");
        assert_eq!(day(date(2000, 1, 1)), "Saturday");
        assert_eq!(day(date(1970, 1, 1)), "Thursday");
        assert_eq!(day(date(2024, 2, 29)), "Thursday");
        assert_eq!(day(date(2027, 1, 3)), "Sunday");
        assert_eq!(day(date(2027, 1, 4)), "Monday");
        assert_eq!(day(date(1, 1, 1)), "Monday");
    }

    /// `date.at(time, zone)` as the `toString` of the instant.
    fn at_in(date: Value, hour: i8, minute: i8, zone_name: &str) -> String {
        let time = time::make(civil::time(hour, minute, 0, 0));
        let zone = zone::make(&zone::lookup(zone_name).expect("a known zone"), zone_name);
        let instant = method("at", vec![date, time, zone]).expect("an instant");
        call(&instant::MODULE, "toString", vec![instant])
            .expect("a string")
            .as_str()
            .unwrap()
            .to_string()
    }

    #[test]
    fn at_turns_local_time_into_an_instant() {
        assert_eq!(
            at_in(date(2026, 12, 30), 9, 30, "America/Sao_Paulo"),
            "2026-12-30T12:30:00Z"
        );
        assert_eq!(
            at_in(date(2026, 12, 30), 9, 30, "UTC"),
            "2026-12-30T09:30:00Z"
        );
        assert_eq!(
            at_in(date(2026, 12, 31), 23, 0, "America/New_York"),
            "2027-01-01T04:00:00Z"
        );
    }

    #[test]
    fn a_time_skipped_by_daylight_saving_moves_forward_by_the_gap() {
        // New York jumps from 02:00 to 03:00 on 2026-03-08: 02:30 does not exist there and is
        // read as 03:30 EDT (UTC-4).
        assert_eq!(
            at_in(date(2026, 3, 8), 2, 30, "America/New_York"),
            "2026-03-08T07:30:00Z"
        );
        assert_eq!(
            at_in(date(2026, 3, 8), 3, 30, "America/New_York"),
            "2026-03-08T07:30:00Z"
        );
        assert_eq!(
            at_in(date(2026, 3, 8), 1, 30, "America/New_York"),
            "2026-03-08T06:30:00Z"
        );
    }

    #[test]
    fn a_time_that_happens_twice_is_the_earlier() {
        // New York goes back from 02:00 EDT to 01:00 EST on 2026-11-01: 01:30 happens at
        // 05:30Z (EDT, UTC-4) and again at 06:30Z (EST, UTC-5).
        assert_eq!(
            at_in(date(2026, 11, 1), 1, 30, "America/New_York"),
            "2026-11-01T05:30:00Z"
        );
        assert_eq!(
            at_in(date(2026, 11, 1), 2, 30, "America/New_York"),
            "2026-11-01T07:30:00Z"
        );
    }

    #[test]
    fn at_out_of_range_is_fatal() {
        let time = time::make(civil::time(0, 0, 0, 0));
        let zone = zone::make(&zone::lookup("Asia/Tokyo").unwrap(), "Asia/Tokyo");
        assert_eq!(
            method("at", vec![date(1, 1, 1), time, zone]),
            Err(Fatal::new("date out of range: years go from 1 to 9999"))
        );
        // The instants end on 9999-12-30T22:00:00.999999999Z (SPEC 13.2).
        let utc = zone::make(&zone::lookup("UTC").unwrap(), "UTC");
        let time = time::make(civil::time(0, 0, 0, 0));
        assert_eq!(
            method("at", vec![date(9999, 12, 31), time.clone(), utc.clone()]),
            Err(Fatal::new("date out of range: years go from 1 to 9999"))
        );
        assert!(method("at", vec![date(9999, 12, 30), time, utc]).is_ok());
    }

    #[test]
    fn compare_orders_by_year_then_month_then_day() {
        use std::cmp::Ordering;
        let cmp = |a: Value, b: Value| method("compare", vec![a, b]);
        assert_eq!(
            cmp(date(2026, 12, 30), date(2027, 1, 1)),
            Ok(Value::order(Ordering::Less))
        );
        assert_eq!(
            cmp(date(2026, 2, 1), date(2026, 1, 31)),
            Ok(Value::order(Ordering::Greater))
        );
        assert_eq!(
            cmp(date(2026, 1, 1), date(2026, 1, 1)),
            Ok(Value::order(Ordering::Equal))
        );
    }

    #[test]
    fn other_values_are_type_errors() {
        let fatal = method("toString", vec![int(1)]).unwrap_err();
        assert!(fatal.internal);
        assert_eq!(fatal.message, "expected Date, found Int");
    }
}
