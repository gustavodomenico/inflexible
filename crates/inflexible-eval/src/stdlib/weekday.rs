//! `weekday`: the `Weekday` type returned by `date::weekday` (decision 0017, SPEC 13.2). Days
//! of the week have no arithmetic: they are matched by name, and `toString` gives that name.

use jiff::civil;

use super::{method, take};
use crate::fatal::Fatal;
use crate::native::{Context, NativeModule, NativeType};
use crate::value::Value;

const TYPE: &str = "Weekday";

pub static MODULE: NativeModule = NativeModule {
    name: "weekday",
    functions: &[method("weekday", "toString", 1, to_string)],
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

/// The name of the day, which is the name of its constructor: `Monday`.
fn to_string(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [day] = take(args)?;
    let data = day.as_data()?;
    if &*data.type_name != TYPE {
        return Err(Fatal::type_error(format!(
            "expected Weekday, found {}",
            day.type_name()
        )));
    }
    Ok(Value::string(data.constructor.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stdlib::testing::{call, int, string};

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
            assert_eq!(
                call(&MODULE, "toString", vec![make(day)]),
                Ok(string(expected))
            );
            day = day.next();
        }
    }

    #[test]
    fn to_string_rejects_other_values() {
        assert!(call(&MODULE, "toString", vec![int(1)]).is_err());
        assert!(
            call(
                &MODULE,
                "toString",
                vec![Value::order(std::cmp::Ordering::Less)]
            )
            .is_err()
        );
    }
}
