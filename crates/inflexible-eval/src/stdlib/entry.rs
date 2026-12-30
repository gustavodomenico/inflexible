//! `entry`: the `Entry(key, value)` type used by `dict` (SPEC 13.2).

use super::{native, take};
use crate::fatal::Fatal;
use crate::native::{Context, NativeModule, NativeType};
use crate::value::Value;

const TYPE: &str = "Entry";
const CONSTRUCTOR: &str = "Entry";
const FIELDS: &[&str] = &["key", "value"];

pub static MODULE: NativeModule = NativeModule {
    name: "entry",
    functions: &[native("entry", "new", 2, new)],
    constants: &[],
    types: &[NativeType {
        name: TYPE,
        constructors: &[(CONSTRUCTOR, FIELDS)],
    }],
    tests_only: false,
};

/// `Entry(key: key, value: value)`.
pub fn make(key: Value, value: Value) -> Value {
    Value::data(TYPE, CONSTRUCTOR, FIELDS, vec![key, value])
}

/// The key and the value of an `Entry`.
pub fn parts(entry: &Value) -> Result<(&Value, &Value), Fatal> {
    let data = entry.as_data()?;
    if &*data.type_name == TYPE
        && let (Some(key), Some(value)) = (data.field("key"), data.field("value"))
    {
        return Ok((key, value));
    }
    Err(Fatal::type_error(format!(
        "expected Entry, found {}",
        entry.type_name()
    )))
}

fn new(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [key, value] = take(args)?;
    Ok(make(key, value))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stdlib::testing::{call, int, string};

    #[test]
    fn new_builds_an_entry() {
        let entry = call(&MODULE, "new", vec![string("a"), int(1)]).expect("an entry");
        assert_eq!(entry.show(), "Entry(key: \"a\", value: 1)");
        assert_eq!(parts(&entry), Ok((&string("a"), &int(1))));
        let built = Value::data(
            "Entry",
            "Entry",
            &["key", "value"],
            vec![string("a"), int(1)],
        );
        assert_eq!(entry, built);
    }

    #[test]
    fn parts_rejects_other_values() {
        assert!(parts(&int(1)).is_err());
        assert!(parts(&Value::some(int(1))).is_err());
    }
}
