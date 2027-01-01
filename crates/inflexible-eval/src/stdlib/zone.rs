//! `zone`: a time zone of the IANA database, such as `America/Sao_Paulo` (decision 0017,
//! SPEC 13.2).
//!
//! A `Zone` value only holds the name; the rules are looked up in the database whenever a
//! conversion needs them. The CLI reads the system's database, the WebAssembly build an
//! embedded copy.

use jiff::tz::TimeZone;

use super::{fields, native, take};
use crate::fatal::Fatal;
use crate::native::{Context, NativeConstant, NativeModule, NativeType};
use crate::value::Value;

const TYPE: &str = "Zone";
const FIELDS: &[&str] = &["name"];

/// The name of `zone::utc`.
const UTC: &str = "UTC";

pub static MODULE: NativeModule = NativeModule {
    name: "zone",
    functions: &[native("zone", "fromString", 1, from_string)],
    constants: &[NativeConstant {
        name: "utc",
        value: utc,
    }],
    types: &[NativeType {
        name: TYPE,
        constructors: &[(TYPE, FIELDS)],
    }],
    tests_only: false,
};

/// The zone called `name` in the time zone database. UTC needs no database, so it works even
/// on a machine without one.
pub(crate) fn lookup(name: &str) -> Option<TimeZone> {
    if name == UTC {
        return Some(TimeZone::UTC);
    }
    TimeZone::get(name).ok()
}

/// `Zone(name: ...)` for `zone`, found by `name`. The database's own spelling is kept, since
/// lookups ignore case: a host that reports `america/sao_paulo` gets `America/Sao_Paulo`.
pub(crate) fn make(zone: &TimeZone, name: &str) -> Value {
    let name = zone.iana_name().unwrap_or(name);
    Value::data(TYPE, TYPE, FIELDS, vec![Value::string(name)])
}

/// The rules of the zone that a `Zone` value names.
pub(crate) fn read(value: &Value) -> Result<TimeZone, Fatal> {
    let [name] = fields(value, TYPE)? else {
        return Err(Fatal::type_error("a Zone has one field"));
    };
    let name = name.as_str()?;
    lookup(name).ok_or_else(|| Fatal::new(format!("time zone {name} is no longer available")))
}

/// The zone called `name`, or UTC when the database does not know it: what `clock.zone()`
/// returns for the zone a host reports.
pub(crate) fn named_or_utc(name: &str) -> Value {
    match lookup(name) {
        Some(zone) => make(&zone, name),
        None => utc(),
    }
}

fn utc() -> Value {
    Value::data(TYPE, TYPE, FIELDS, vec![Value::string(UTC)])
}

/// `zone::fromString`: only the exact name of the database is a zone, so each zone has one
/// spelling. The lookup ignores case, which lets the error name the right spelling.
fn from_string(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [name] = take(args)?;
    let name = name.as_str()?;
    Ok(match lookup(name) {
        Some(zone) => match zone.iana_name() {
            Some(canonical) if canonical != name => Value::err(Value::string(format!(
                "\"{name}\" is not a time zone: the name is written \"{canonical}\""
            ))),
            _ => Value::ok(make(&zone, name)),
        },
        None => Value::err(Value::string(format!("\"{name}\" is not a time zone"))),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stdlib::testing::{call, string};

    fn from(name: &str) -> Value {
        call(&MODULE, "fromString", vec![string(name)]).expect("a result")
    }

    #[test]
    fn from_string_accepts_iana_names() {
        assert_eq!(
            from("America/Sao_Paulo").show(),
            "Ok(Zone(name: \"America/Sao_Paulo\"))"
        );
        assert_eq!(
            from("America/New_York").show(),
            "Ok(Zone(name: \"America/New_York\"))"
        );
        assert_eq!(from("UTC"), Value::ok(utc()));
        assert_eq!(utc().show(), "Zone(name: \"UTC\")");
    }

    #[test]
    fn from_string_rejects_other_spellings_and_names_the_canonical_one() {
        for (name, canonical) in [
            ("america/sao_paulo", "America/Sao_Paulo"),
            ("AMERICA/NEW_YORK", "America/New_York"),
            ("utc", "UTC"),
        ] {
            assert_eq!(
                from(name),
                Value::err(string(&format!(
                    "\"{name}\" is not a time zone: the name is written \"{canonical}\""
                ))),
                "{name}"
            );
        }
    }

    #[test]
    fn from_string_rejects_other_names() {
        for name in ["Mars/Olympus", "", "-03:00", "Sao Paulo", "../etc/passwd"] {
            assert_eq!(
                from(name),
                Value::err(string(&format!("\"{name}\" is not a time zone"))),
                "{name}"
            );
        }
    }

    #[test]
    fn unknown_host_zones_become_utc() {
        assert_eq!(named_or_utc("Mars/Olympus"), utc());
        assert_eq!(
            named_or_utc("Asia/Tokyo"),
            make(&lookup("Asia/Tokyo").unwrap(), "Asia/Tokyo")
        );
    }
}
