//! `pair`: the `Pair(first, second)` type returned by `list::zip` and `list::indexed`
//! (SPEC 13.2).

use super::{native, take};
use crate::fatal::Fatal;
use crate::native::{Context, NativeModule, NativeType};
use crate::value::Value;

const TYPE: &str = "Pair";
const CONSTRUCTOR: &str = "Pair";
const FIELDS: &[&str] = &["first", "second"];

pub static MODULE: NativeModule = NativeModule {
    name: "pair",
    functions: &[native("pair", "new", 2, new)],
    constants: &[],
    types: &[NativeType {
        name: TYPE,
        constructors: &[(CONSTRUCTOR, FIELDS)],
    }],
    tests_only: false,
};

/// `Pair(first: first, second: second)`.
pub fn make(first: Value, second: Value) -> Value {
    Value::data(TYPE, CONSTRUCTOR, FIELDS, vec![first, second])
}

fn new(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [first, second] = take(args)?;
    Ok(make(first, second))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stdlib::testing::{call, int, string};

    #[test]
    fn new_builds_a_pair() {
        let pair = call(&MODULE, "new", vec![string("a"), int(1)]).expect("a pair");
        assert_eq!(pair.show(), "Pair(first: \"a\", second: 1)");
        let built = Value::data(
            "Pair",
            "Pair",
            &["first", "second"],
            vec![string("a"), int(1)],
        );
        assert_eq!(pair, built);
        let data = pair.as_data().expect("data");
        assert_eq!(data.field("first"), Some(&string("a")));
        assert_eq!(data.field("second"), Some(&int(1)));
    }
}
