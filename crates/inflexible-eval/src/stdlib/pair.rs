//! `pair`: the `Pair(first, second)` type returned by `list::zip` and `list::indexed`
//! (SPEC 13.2).

use crate::native::{NativeModule, NativeType};
use crate::value::Value;

const TYPE: &str = "Pair";
const CONSTRUCTOR: &str = "Pair";
const FIELDS: &[&str] = &["first", "second"];

pub static MODULE: NativeModule = NativeModule {
    name: "pair",
    functions: &[],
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stdlib::testing::{int, string};

    #[test]
    fn make_builds_a_pair() {
        let pair = make(string("a"), int(1));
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
