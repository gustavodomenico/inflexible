//! `set`: immutable ordered sets (SPEC 13.2).

use imbl::OrdSet;

use super::{method, native, take};
use crate::fatal::Fatal;
use crate::native::{Context, NativeModule};
use crate::value::Value;

pub static MODULE: NativeModule = NativeModule {
    name: "set",
    functions: &[
        native("set", "empty", 0, empty),
        native("set", "fromList", 1, from_list),
        method("set", "toList", 1, to_list),
        method("set", "has", 2, has),
        method("set", "insert", 2, insert),
        method("set", "remove", 2, remove),
        method("set", "union", 2, union),
        method("set", "intersection", 2, intersection),
        method("set", "difference", 2, difference),
        method("set", "length", 1, length),
        method("set", "isEmpty", 1, is_empty),
    ],
    constants: &[],
    types: &[],
    tests_only: false,
};

fn empty(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [] = take(args)?;
    Ok(Value::Set(OrdSet::new()))
}

fn from_list(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [xs] = take(args)?;
    Ok(Value::Set(xs.as_list()?.iter().cloned().collect()))
}

/// The elements, sorted.
fn to_list(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [s] = take(args)?;
    Ok(Value::List(s.as_set()?.iter().cloned().collect()))
}

fn has(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [s, x] = take(args)?;
    Ok(Value::bool(s.as_set()?.contains(&x)))
}

fn insert(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [s, x] = take(args)?;
    Ok(Value::Set(s.as_set()?.update(x)))
}

fn remove(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [s, x] = take(args)?;
    Ok(Value::Set(s.as_set()?.without(&x)))
}

fn union(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [a, b] = take(args)?;
    Ok(Value::Set(a.as_set()?.clone().union(b.as_set()?.clone())))
}

fn intersection(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [a, b] = take(args)?;
    Ok(Value::Set(
        a.as_set()?.clone().intersection(b.as_set()?.clone()),
    ))
}

/// The elements of `a` that are not in `b`.
fn difference(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [a, b] = take(args)?;
    // `OrdSet::difference` is the symmetric difference; `relative_complement` is `a - b`.
    Ok(Value::Set(
        a.as_set()?.clone().relative_complement(b.as_set()?.clone()),
    ))
}

fn length(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [s] = take(args)?;
    Ok(Value::int(s.as_set()?.len()))
}

fn is_empty(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [s] = take(args)?;
    Ok(Value::bool(s.as_set()?.is_empty()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stdlib::testing::{call, int, ints, strings};

    fn set(values: &[i64]) -> Value {
        call(&MODULE, "fromList", vec![ints(values)]).expect("a set")
    }

    fn elements(s: Value) -> Result<Value, Fatal> {
        call(&MODULE, "toList", vec![s])
    }

    #[test]
    fn from_list_dedups_and_to_list_is_sorted() {
        assert_eq!(elements(set(&[3, 1, 2, 3, 1])), Ok(ints(&[1, 2, 3])));
        let words = call(
            &MODULE,
            "fromList",
            vec![strings(&["pear", "apple", "fig"])],
        );
        assert_eq!(
            elements(words.expect("a set")),
            Ok(strings(&["apple", "fig", "pear"]))
        );
        let empty = call(&MODULE, "empty", vec![]).expect("a set");
        assert_eq!(call(&MODULE, "isEmpty", vec![empty]), Ok(Value::bool(true)));
        assert_eq!(call(&MODULE, "length", vec![set(&[1, 1, 2])]), Ok(int(2)));
    }

    #[test]
    fn has_insert_remove() {
        let s = set(&[1, 2]);
        assert_eq!(
            call(&MODULE, "has", vec![s.clone(), int(2)]),
            Ok(Value::bool(true))
        );
        assert_eq!(
            call(&MODULE, "has", vec![s.clone(), int(3)]),
            Ok(Value::bool(false))
        );
        let inserted = call(&MODULE, "insert", vec![s.clone(), int(0)]).expect("a set");
        assert_eq!(elements(inserted), Ok(ints(&[0, 1, 2])));
        let removed = call(&MODULE, "remove", vec![s.clone(), int(1)]).expect("a set");
        assert_eq!(elements(removed), Ok(ints(&[2])));
        assert_eq!(elements(s), Ok(ints(&[1, 2])));
    }

    #[test]
    fn set_operations() {
        let (a, b) = (set(&[1, 2, 3]), set(&[2, 3, 4]));
        let op = |name: &str| elements(call(&MODULE, name, vec![a.clone(), b.clone()])?);
        assert_eq!(op("union"), Ok(ints(&[1, 2, 3, 4])));
        assert_eq!(op("intersection"), Ok(ints(&[2, 3])));
        assert_eq!(op("difference"), Ok(ints(&[1])));
    }

    #[test]
    fn wrong_types_are_type_errors() {
        assert!(call(&MODULE, "union", vec![set(&[1]), ints(&[1])]).is_err());
    }
}
