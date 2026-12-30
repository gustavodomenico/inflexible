//! `weekday`: the `Weekday` type returned by `date::weekday` (decision 0017, SPEC 13.2). Days
//! of the week have no arithmetic, so the module has no functions: they are matched by name.

use jiff::civil;

use crate::native::{NativeModule, NativeType};
use crate::value::Value;

const TYPE: &str = "Weekday";

pub static MODULE: NativeModule = NativeModule {
    name: "weekday",
    functions: &[],
    constants: &[],
    types: &[NativeType {
        name: TYPE,
        constructors: &[
            ("Monday", &[]),
            ("Tuesday", &[]),
            ("Wednesday", &[]),
            ("Thursday", &[]),
            ("Friday", &[]),
            ("Saturday", &[]),
            ("Sunday", &[]),
        ],
    }],
    tests_only: false,
};

/// The `Weekday` value of `day`.
pub(crate) fn make(day: civil::Weekday) -> Value {
    let [weekday] = MODULE.types else {
        unreachable!("the module declares one type")
    };
    // The constructors are declared from Monday, which is jiff's offset 0.
    let (constructor, _) = weekday.constructors[day.to_monday_zero_offset() as usize];
    Value::data(TYPE, constructor, &[], Vec::new())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constructors_follow_jiff_from_monday() {
        let mut day = civil::Weekday::Monday;
        for expected in [
            "Monday",
            "Tuesday",
            "Wednesday",
            "Thursday",
            "Friday",
            "Saturday",
            "Sunday",
        ] {
            assert_eq!(make(day).show(), expected);
            day = day.next();
        }
    }
}
