//! Documents: the values of `json::Json` and `resource::Resource`, which have the same cases,
//! and the methods that read them by hand (decision 0024, SPEC 13.2).
//!
//! A document is an ordinary value of its type: `Null`, `Bool(value)`, `Int(value)`,
//! `Float(value)`, `String(value)`, `List(items)` or `Object(fields)`, where `fields` is a list
//! of `Entry(String, document)` in the order of the source. The reading methods return a
//! `Result` whose error names the path of what was read (`server.port`, `servers[0].host`); the
//! path travels with the value ([`crate::value::Data::path`]), set by the methods and by
//! `decode` when they take a part out of a document.

use std::rc::Rc;

use imbl::Vector;
use num_bigint::BigInt;
use num_traits::ToPrimitive;

use super::{entry, take};
use crate::fatal::Fatal;
use crate::native::Context;
use crate::value::{Data, Value};

/// The case of a document, read through [`view`].
pub(crate) enum View<'a> {
    Null,
    Bool(bool),
    Int(&'a Value),
    Float(f64),
    String(&'a Value),
    List(&'a Vector<Value>),
    /// The entries, each an `Entry(key, value)`.
    Object(&'a Vector<Value>),
}

/// Reads the case of a document.
pub(crate) fn view(doc: &Value) -> Result<View<'_>, Fatal> {
    let data = doc.as_data()?;
    let first = data.fields.first();
    Ok(match (&*data.constructor, first) {
        ("Null", _) => View::Null,
        ("Bool", Some(value)) => View::Bool(value.as_bool()?),
        ("Int", Some(value @ Value::Int(_))) => View::Int(value),
        ("Float", Some(Value::Float(x))) => View::Float(*x),
        ("String", Some(value @ Value::String(_))) => View::String(value),
        ("List", Some(Value::List(items))) => View::List(items),
        ("Object", Some(Value::List(entries))) => View::Object(entries),
        _ => {
            return Err(Fatal::type_error(format!(
                "expected a Json or Resource, found {}",
                doc.type_name()
            )));
        }
    })
}

/// The name of the case of a document, for messages: `Int`, `Object`...
pub(crate) fn case(doc: &Value) -> &str {
    match doc {
        Value::Data(data) => &data.constructor,
        _ => "a value",
    }
}

// ----- Building -------------------------------------------------------------------------------

/// A document of the type `kind` (`Json` or `Resource`), with the case `constructor`.
fn make(kind: &str, constructor: &str, field: &str, value: Value) -> Value {
    Value::data(kind, constructor, &[field], vec![value])
}

pub(crate) fn null(kind: &str) -> Value {
    Value::data(kind, "Null", &[], Vec::new())
}

pub(crate) fn boolean(kind: &str, value: bool) -> Value {
    make(kind, "Bool", "value", Value::bool(value))
}

pub(crate) fn int(kind: &str, value: BigInt) -> Value {
    make(kind, "Int", "value", Value::int(value))
}

pub(crate) fn float(kind: &str, value: f64) -> Value {
    make(kind, "Float", "value", Value::finite(value))
}

pub(crate) fn string(kind: &str, value: impl Into<Rc<str>>) -> Value {
    make(kind, "String", "value", Value::string(value))
}

pub(crate) fn list(kind: &str, items: Vec<Value>) -> Value {
    make(
        kind,
        "List",
        "items",
        Value::List(items.into_iter().collect()),
    )
}

pub(crate) fn object(kind: &str, fields: Vec<(String, Value)>) -> Value {
    let entries = fields
        .into_iter()
        .map(|(key, value)| entry::make(Value::string(key), value))
        .collect();
    make(kind, "Object", "fields", Value::List(entries))
}

// ----- Paths ----------------------------------------------------------------------------------

/// Where `doc` is in the document it was read from; empty at the root.
pub(crate) fn path_of(doc: &Value) -> &str {
    match doc {
        Value::Data(data) => data.path.as_deref().map_or("", String::as_str),
        _ => "",
    }
}

/// `doc` as the part of a document at `path`.
pub(crate) fn at_path(doc: &Value, path: &str) -> Value {
    match doc {
        Value::Data(data) => Value::Data(Rc::new(Data {
            type_name: data.type_name.clone(),
            constructor: data.constructor.clone(),
            fields: data.fields.clone(),
            field_names: data.field_names.clone(),
            path: (!path.is_empty()).then(|| Rc::new(path.to_string())),
        })),
        other => other.clone(),
    }
}

pub(crate) fn key_path(parent: &str, key: &str) -> String {
    if parent.is_empty() {
        key.to_string()
    } else {
        format!("{parent}.{key}")
    }
}

pub(crate) fn index_path(parent: &str, index: usize) -> String {
    format!("{parent}[{index}]")
}

/// ` at `server.port``, or nothing at the root.
pub(crate) fn at_text(path: &str) -> String {
    if path.is_empty() {
        String::new()
    } else {
        format!(" at `{path}`")
    }
}

/// "expected Int at `server.port`, found String".
pub(crate) fn expected(what: &str, path: &str, found: &Value) -> String {
    format!("expected {what}{}, found {}", at_text(path), case(found))
}

fn fail(message: String) -> Result<Value, Fatal> {
    Ok(Value::err(Value::string(message)))
}

// ----- Reading by hand ------------------------------------------------------------------------

/// The value of `key` in the entries of an object.
pub(crate) fn lookup<'a>(
    entries: &'a Vector<Value>,
    key: &str,
) -> Result<Option<&'a Value>, Fatal> {
    for item in entries {
        let (name, value) = entry::parts(item)?;
        if name.as_str()? == key {
            return Ok(Some(value));
        }
    }
    Ok(None)
}

/// `field(d, name)`: the value of a field of an object.
pub(crate) fn field(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [doc, name] = take(args)?;
    let name = name.as_str()?;
    let path = path_of(&doc);
    let View::Object(entries) = view(&doc)? else {
        return fail(expected("Object", path, &doc));
    };
    match lookup(entries, name)? {
        Some(value) => Ok(Value::ok(at_path(value, &key_path(path, name)))),
        None => fail(missing_field(name, path)),
    }
}

/// "missing field `port`", or "missing field `port` in `server`".
pub(crate) fn missing_field(name: &str, path: &str) -> String {
    if path.is_empty() {
        format!("missing field `{name}`")
    } else {
        format!("missing field `{name}` in `{path}`")
    }
}

/// `at(d, index)`: an item of a list.
pub(crate) fn at(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [doc, index] = take(args)?;
    let index = index.as_int()?;
    let path = path_of(&doc);
    let View::List(items) = view(&doc)? else {
        return fail(expected("List", path, &doc));
    };
    match index
        .to_usize()
        .and_then(|i| items.get(i).map(|item| (i, item)))
    {
        Some((i, item)) => Ok(Value::ok(at_path(item, &index_path(path, i)))),
        None => fail(format!(
            "index {index} is out of range{}: the list has {} items",
            at_text(path),
            items.len()
        )),
    }
}

pub(crate) fn to_int(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [doc] = take(args)?;
    match view(&doc)? {
        View::Int(value) => Ok(Value::ok(value.clone())),
        _ => fail(expected("Int", path_of(&doc), &doc)),
    }
}

/// An `Int` document is also a valid `Float`: `{"radius": 2}`.
pub(crate) fn to_float(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [doc] = take(args)?;
    match view(&doc)? {
        View::Float(x) => Ok(Value::ok(Value::finite(x))),
        View::Int(n) => match n.as_int()?.to_f64().filter(|x| x.is_finite()) {
            Some(x) => Ok(Value::ok(Value::finite(x))),
            None => fail(format!(
                "the Int{} is too large for a Float",
                at_text(path_of(&doc))
            )),
        },
        _ => fail(expected("Float", path_of(&doc), &doc)),
    }
}

pub(crate) fn to_string(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [doc] = take(args)?;
    match view(&doc)? {
        View::String(value) => Ok(Value::ok(value.clone())),
        _ => fail(expected("String", path_of(&doc), &doc)),
    }
}

pub(crate) fn to_bool(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [doc] = take(args)?;
    match view(&doc)? {
        View::Bool(value) => Ok(Value::ok(Value::bool(value))),
        _ => fail(expected("Bool", path_of(&doc), &doc)),
    }
}

pub(crate) fn to_list(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [doc] = take(args)?;
    let path = path_of(&doc);
    match view(&doc)? {
        View::List(items) => {
            let items = items
                .iter()
                .enumerate()
                .map(|(index, item)| at_path(item, &index_path(path, index)))
                .collect();
            Ok(Value::ok(Value::List(items)))
        }
        _ => fail(expected("List", path, &doc)),
    }
}
