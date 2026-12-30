//! `dict`: immutable dictionaries ordered by key (SPEC 13.2).

use imbl::OrdMap;

use super::{entry, method, native, take};
use crate::fatal::Fatal;
use crate::native::{Context, NativeModule};
use crate::value::Value;

pub static MODULE: NativeModule = NativeModule {
    name: "dict",
    functions: &[
        native("dict", "empty", 0, empty),
        native("dict", "fromList", 1, from_list),
        method("dict", "toList", 1, to_list),
        method("dict", "get", 2, get),
        method("dict", "has", 2, has),
        method("dict", "insert", 3, insert),
        method("dict", "remove", 2, remove),
        method("dict", "keys", 1, keys),
        method("dict", "values", 1, values),
        method("dict", "length", 1, length),
        method("dict", "isEmpty", 1, is_empty),
    ],
    constants: &[],
    types: &[],
    tests_only: false,
};

fn empty(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [] = take(args)?;
    Ok(Value::Dict(OrdMap::new()))
}

/// A dictionary from a list of `Entry` values; when a key repeats, the later entry wins.
fn from_list(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [entries] = take(args)?;
    let mut map = OrdMap::new();
    for item in entries.as_list()? {
        let (key, value) = entry::parts(item)?;
        map.insert(key.clone(), value.clone());
    }
    Ok(Value::Dict(map))
}

/// The entries, sorted by key.
fn to_list(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [d] = take(args)?;
    let entries = d.as_dict()?.iter();
    Ok(Value::List(
        entries
            .map(|(key, value)| entry::make(key.clone(), value.clone()))
            .collect(),
    ))
}

fn get(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [d, key] = take(args)?;
    Ok(Value::option(d.as_dict()?.get(&key).cloned()))
}

fn has(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [d, key] = take(args)?;
    Ok(Value::bool(d.as_dict()?.contains_key(&key)))
}

fn insert(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [d, key, value] = take(args)?;
    Ok(Value::Dict(d.as_dict()?.update(key, value)))
}

fn remove(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [d, key] = take(args)?;
    Ok(Value::Dict(d.as_dict()?.without(&key)))
}

/// The keys, sorted.
fn keys(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [d] = take(args)?;
    Ok(Value::List(d.as_dict()?.keys().cloned().collect()))
}

/// The values, in the order of their keys.
fn values(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [d] = take(args)?;
    Ok(Value::List(d.as_dict()?.values().cloned().collect()))
}

fn length(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [d] = take(args)?;
    Ok(Value::int(d.as_dict()?.len()))
}

fn is_empty(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [d] = take(args)?;
    Ok(Value::bool(d.as_dict()?.is_empty()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stdlib::entry::make;
    use crate::stdlib::testing::{call, int, ints, list, string, strings};

    fn sample() -> Value {
        let entries = list(vec![
            make(string("b"), int(2)),
            make(string("a"), int(1)),
            make(string("c"), int(3)),
            make(string("a"), int(10)),
        ]);
        call(&MODULE, "fromList", vec![entries]).expect("a dict")
    }

    #[test]
    fn empty_dict() {
        let d = call(&MODULE, "empty", vec![]).expect("a dict");
        assert_eq!(
            call(&MODULE, "isEmpty", vec![d.clone()]),
            Ok(Value::bool(true))
        );
        assert_eq!(call(&MODULE, "length", vec![d]), Ok(int(0)));
    }

    #[test]
    fn from_list_later_keys_win_and_to_list_is_sorted() {
        let d = sample();
        assert_eq!(call(&MODULE, "length", vec![d.clone()]), Ok(int(3)));
        assert_eq!(
            call(&MODULE, "toList", vec![d.clone()]),
            Ok(list(vec![
                make(string("a"), int(10)),
                make(string("b"), int(2)),
                make(string("c"), int(3)),
            ]))
        );
        assert_eq!(
            call(&MODULE, "keys", vec![d.clone()]),
            Ok(strings(&["a", "b", "c"]))
        );
        assert_eq!(call(&MODULE, "values", vec![d]), Ok(ints(&[10, 2, 3])));
    }

    #[test]
    fn get_has_insert_remove() {
        let d = sample();
        assert_eq!(
            call(&MODULE, "get", vec![d.clone(), string("b")]),
            Ok(Value::some(int(2)))
        );
        assert_eq!(
            call(&MODULE, "get", vec![d.clone(), string("z")]),
            Ok(Value::none())
        );
        assert_eq!(
            call(&MODULE, "has", vec![d.clone(), string("c")]),
            Ok(Value::bool(true))
        );
        let inserted =
            call(&MODULE, "insert", vec![d.clone(), string("b"), int(20)]).expect("a dict");
        assert_eq!(
            call(&MODULE, "get", vec![inserted, string("b")]),
            Ok(Value::some(int(20)))
        );
        // The original dictionary is unchanged.
        assert_eq!(
            call(&MODULE, "get", vec![d.clone(), string("b")]),
            Ok(Value::some(int(2)))
        );
        let removed = call(&MODULE, "remove", vec![d, string("a")]).expect("a dict");
        assert_eq!(
            call(&MODULE, "keys", vec![removed]),
            Ok(strings(&["b", "c"]))
        );
    }

    #[test]
    fn from_list_rejects_non_entries() {
        assert!(call(&MODULE, "fromList", vec![ints(&[1])]).is_err());
        assert!(call(&MODULE, "keys", vec![ints(&[1])]).is_err());
    }
}
