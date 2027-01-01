//! Runtime values.
//!
//! Every value is immutable. Large values are shared by reference counting (`Rc`), and lists,
//! dictionaries and sets are persistent structures (`imbl`), so "changing" one creates a new
//! value that shares most of its memory with the old one.

use std::cmp::Ordering;
use std::fmt::Write;
use std::rc::Rc;

use imbl::{OrdMap, OrdSet, Vector};
use num_bigint::BigInt;

use crate::fatal::Fatal;
use crate::native::NativeFunction;

#[derive(Debug, Clone)]
pub enum Value {
    /// Arbitrary precision integer.
    Int(Rc<BigInt>),
    /// 64-bit float; never NaN or infinite (operations that would produce them are fatal).
    Float(f64),
    String(Rc<str>),
    List(Vector<Value>),
    Dict(OrdMap<Value, Value>),
    Set(OrdSet<Value>),
    /// A value built by a constructor: `True`, `Some(1)`, `User(name: "Ana", ...)`.
    Data(Rc<Data>),
    Function(Rc<Function>),
}

/// A value built by a constructor of a type.
#[derive(Debug, Clone)]
pub struct Data {
    /// The type, such as `Bool` or `User` (for display and error messages).
    pub type_name: Rc<str>,
    /// The constructor, such as `True` or `Some`.
    pub constructor: Rc<str>,
    /// Field values, in declaration order.
    pub fields: Vec<Value>,
    /// Field names, in declaration order (shared by every value of the constructor). Prelude
    /// constructors with a positional field use the names `value` (`Some`, `Ok`) and `error`
    /// (`Err`).
    pub field_names: Rc<[Rc<str>]>,
    /// Where a document value (`Json`, `Resource`) is in the document it was read from, such as
    /// `server.ports[0]`, for error messages (decision 0024). It is not part of the value:
    /// comparison and display ignore it. `None` for every other value.
    pub path: Option<Rc<String>>,
}

/// Dropping a value drops what it holds, so a linked structure (a project type nested a million
/// levels deep, such as a list built with `Link(next: ...)`) would be dropped by a recursion as
/// deep as the structure, which overflows the native stack. The values that own others (`Data`
/// and closures) dismantle such structures in a loop instead: see [`drop_nested`].
impl Drop for Data {
    fn drop(&mut self) {
        if self.fields.iter().any(owns_nested) {
            drop_nested(std::mem::take(&mut self.fields));
        }
    }
}

impl Data {
    /// The value of a field, by name.
    pub fn field(&self, name: &str) -> Option<&Value> {
        self.field_names
            .iter()
            .position(|field| &**field == name)
            .map(|index| &self.fields[index])
    }
}

/// Something that can be called.
#[derive(Debug)]
pub enum Function {
    /// A function of the standard library, implemented in Rust.
    Native(&'static NativeFunction),
    /// A top-level function or a lambda of the program.
    Closure(Closure),
}

/// A function of the program together with the values it captured. Top-level functions
/// capture nothing. The interpreter defines what `code` contains.
#[derive(Debug)]
pub struct Closure {
    pub code: Rc<crate::ir::Function>,
    pub captured: Rc<[Value]>,
}

impl Drop for Closure {
    fn drop(&mut self) {
        if Rc::strong_count(&self.captured) == 1 && self.captured.iter().any(owns_nested) {
            drop_nested(take_captured(&mut self.captured));
        }
    }
}

/// Lists longer than this are dropped as usual by [`drop_nested`]: taking them apart costs a copy
/// of every element when they are shared, and a deep structure whose every level holds such a
/// list would not fit in memory anyway.
const DISMANTLED_LIST_LENGTH: usize = 32;

/// Whether dropping `value` (the last reference to it) would drop values nested in it that own
/// further values in turn: the start of a possibly deep structure.
fn owns_nested(value: &Value) -> bool {
    match value {
        Value::List(items) => {
            items.len() <= DISMANTLED_LIST_LENGTH && items.iter().any(owns_nested_directly)
        }
        other => owns_nested_directly(other),
    }
}

fn owns_nested_directly(value: &Value) -> bool {
    match value {
        Value::Data(data) => Rc::strong_count(data) == 1 && !data.fields.is_empty(),
        Value::Function(function) => {
            Rc::strong_count(function) == 1
                && matches!(&**function, Function::Closure(closure) if !closure.captured.is_empty())
        }
        _ => false,
    }
}

/// Drops `pending` and everything only it holds, in a loop: the fields of a `Data` and the
/// captured values of a closure are moved to `pending` before the value itself is dropped, so
/// no drop recurses into the next level.
fn drop_nested(mut pending: Vec<Value>) {
    while let Some(value) = pending.pop() {
        match value {
            Value::Data(data) => {
                if let Some(mut data) = Rc::into_inner(data) {
                    pending.append(&mut data.fields);
                }
            }
            Value::Function(function) => {
                if let Some(Function::Closure(mut closure)) = Rc::into_inner(function)
                    && Rc::strong_count(&closure.captured) == 1
                {
                    pending.extend(take_captured(&mut closure.captured));
                }
            }
            Value::List(items) if items.len() <= DISMANTLED_LIST_LENGTH => pending.extend(items),
            other => drop(other),
        }
    }
}

/// The values of `captured`, which is left empty. The caller holds the only reference to them.
fn take_captured(captured: &mut Rc<[Value]>) -> Vec<Value> {
    let values = std::mem::replace(captured, Rc::from(Vec::new()));
    let copies = values.iter().cloned().collect();
    drop(values);
    copies
}

// ----- Construction helpers -------------------------------------------------------------------

impl Value {
    pub fn int(n: impl Into<BigInt>) -> Value {
        Value::Int(Rc::new(n.into()))
    }

    pub fn string(text: impl Into<Rc<str>>) -> Value {
        Value::String(text.into())
    }

    /// A value of a type with named fields.
    pub fn data(
        type_name: &str,
        constructor: &str,
        field_names: &[&str],
        fields: Vec<Value>,
    ) -> Value {
        debug_assert_eq!(field_names.len(), fields.len());
        Value::Data(Rc::new(Data {
            type_name: type_name.into(),
            constructor: constructor.into(),
            fields,
            field_names: field_names.iter().map(|name| Rc::from(*name)).collect(),
            path: None,
        }))
    }

    pub fn bool(value: bool) -> Value {
        Value::data(
            "Bool",
            if value { "True" } else { "False" },
            &[],
            Vec::new(),
        )
    }

    pub fn unit() -> Value {
        Value::data("Unit", "Unit", &[], Vec::new())
    }

    pub fn some(value: Value) -> Value {
        Value::data("Option", "Some", &["value"], vec![value])
    }

    pub fn none() -> Value {
        Value::data("Option", "None", &[], Vec::new())
    }

    pub fn option(value: Option<Value>) -> Value {
        value.map_or_else(Value::none, Value::some)
    }

    pub fn ok(value: Value) -> Value {
        Value::data("Result", "Ok", &["value"], vec![value])
    }

    pub fn err(error: Value) -> Value {
        Value::data("Result", "Err", &["error"], vec![error])
    }

    /// `order::Less`, `order::Equal` or `order::Greater`.
    pub fn order(ordering: Ordering) -> Value {
        let constructor = match ordering {
            Ordering::Less => "Less",
            Ordering::Equal => "Equal",
            Ordering::Greater => "Greater",
        };
        Value::data("Order", constructor, &[], Vec::new())
    }

    /// A finite float. Float has one zero (SPEC 3.1): `-0.0` becomes `0.0` here, so `==`,
    /// `compare`, `toString`, JSON and the keys of a `Dict` agree, and `-0.0` never prints.
    /// Every `Float` the interpreter makes goes through this function, or through
    /// [`Value::float`], which also refuses NaN and infinity.
    pub fn finite(x: f64) -> Value {
        Value::Float(if x == 0.0 { 0.0 } else { x })
    }

    /// A float, or a fatal error when the result is NaN or infinite (they do not exist in
    /// inflexible).
    pub fn float(x: f64) -> Result<Value, Fatal> {
        if x.is_finite() {
            Ok(Value::finite(x))
        } else {
            Err(Fatal::new("float result is too large or undefined"))
        }
    }
}

// ----- Accessors ------------------------------------------------------------------------------
//
// The type checker keeps values of the wrong type from reaching a native function or an
// operator. These accessors still turn a mistake into a fatal error instead of a crash.

impl Value {
    /// A short name of the value's type, for error messages.
    pub fn type_name(&self) -> String {
        match self {
            Value::Int(_) => "Int".to_string(),
            Value::Float(_) => "Float".to_string(),
            Value::String(_) => "String".to_string(),
            Value::List(_) => "List".to_string(),
            Value::Dict(_) => "Dict".to_string(),
            Value::Set(_) => "Set".to_string(),
            Value::Data(data) => data.type_name.to_string(),
            Value::Function(_) => "a function".to_string(),
        }
    }

    fn expected(&self, what: &str) -> Fatal {
        Fatal::type_error(format!("expected {what}, found {}", self.type_name()))
    }

    pub fn as_int(&self) -> Result<&BigInt, Fatal> {
        match self {
            Value::Int(n) => Ok(n),
            other => Err(other.expected("Int")),
        }
    }

    pub fn as_float(&self) -> Result<f64, Fatal> {
        match self {
            Value::Float(x) => Ok(*x),
            other => Err(other.expected("Float")),
        }
    }

    pub fn as_str(&self) -> Result<&str, Fatal> {
        match self {
            Value::String(text) => Ok(text),
            other => Err(other.expected("String")),
        }
    }

    pub fn as_list(&self) -> Result<&Vector<Value>, Fatal> {
        match self {
            Value::List(items) => Ok(items),
            other => Err(other.expected("List")),
        }
    }

    pub fn as_dict(&self) -> Result<&OrdMap<Value, Value>, Fatal> {
        match self {
            Value::Dict(entries) => Ok(entries),
            other => Err(other.expected("Dict")),
        }
    }

    pub fn as_set(&self) -> Result<&OrdSet<Value>, Fatal> {
        match self {
            Value::Set(items) => Ok(items),
            other => Err(other.expected("Set")),
        }
    }

    pub fn as_data(&self) -> Result<&Data, Fatal> {
        match self {
            Value::Data(data) => Ok(data),
            other => Err(other.expected("a value of a type")),
        }
    }

    pub fn as_bool(&self) -> Result<bool, Fatal> {
        match self {
            Value::Data(data) if &*data.type_name == "Bool" => Ok(&*data.constructor == "True"),
            other => Err(other.expected("Bool")),
        }
    }

    /// `Some(x)` as `Some(&x)`, `None` as `None`.
    pub fn as_option(&self) -> Result<Option<&Value>, Fatal> {
        match self {
            Value::Data(data) if &*data.type_name == "Option" => Ok(data.fields.first()),
            other => Err(other.expected("Option")),
        }
    }

    /// `Ok(x)` as `Ok(&x)`, `Err(e)` as `Err(&e)`.
    pub fn as_result(&self) -> Result<Result<&Value, &Value>, Fatal> {
        match self {
            Value::Data(data) if &*data.type_name == "Result" => match &*data.constructor {
                "Ok" => Ok(Ok(&data.fields[0])),
                _ => Ok(Err(&data.fields[0])),
            },
            other => Err(other.expected("Result")),
        }
    }

    /// `Less`, `Equal` or `Greater` as an `Ordering`.
    pub fn as_order(&self) -> Result<Ordering, Fatal> {
        match self {
            Value::Data(data) if &*data.type_name == "Order" => Ok(match &*data.constructor {
                "Less" => Ordering::Less,
                "Equal" => Ordering::Equal,
                _ => Ordering::Greater,
            }),
            other => Err(other.expected("Order")),
        }
    }
}

// ----- Equality and ordering ------------------------------------------------------------------
//
// Values compare structurally. Functions are not comparable in the language (SPEC 3.5); the type
// checker will reject it, and until then they compare by identity so these traits stay total.

impl PartialEq for Value {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for Value {}

impl PartialOrd for Value {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Value {
    fn cmp(&self, other: &Self) -> Ordering {
        match (self, other) {
            (Value::Int(a), Value::Int(b)) => a.cmp(b),
            // The zeros are equal: a `-0.0` that was not normalized still agrees with `0.0`.
            (Value::Float(a), Value::Float(b)) => (a + 0.0).total_cmp(&(b + 0.0)),
            (Value::String(a), Value::String(b)) => a.cmp(b),
            (Value::List(a), Value::List(b)) => a.iter().cmp(b.iter()),
            (Value::Dict(a), Value::Dict(b)) => a.iter().cmp(b.iter()),
            (Value::Set(a), Value::Set(b)) => a.iter().cmp(b.iter()),
            (Value::Data(a), Value::Data(b)) => a
                .type_name
                .cmp(&b.type_name)
                .then_with(|| a.constructor.cmp(&b.constructor))
                .then_with(|| a.fields.iter().cmp(b.fields.iter())),
            (Value::Function(a), Value::Function(b)) => Rc::as_ptr(a).cmp(&Rc::as_ptr(b)),
            _ => self.rank().cmp(&other.rank()),
        }
    }
}

impl Value {
    fn rank(&self) -> u8 {
        match self {
            Value::Int(_) => 0,
            Value::Float(_) => 1,
            Value::String(_) => 2,
            Value::List(_) => 3,
            Value::Dict(_) => 4,
            Value::Set(_) => 5,
            Value::Data(_) => 6,
            Value::Function(_) => 7,
        }
    }
}

// ----- Display --------------------------------------------------------------------------------

impl Value {
    /// The value written as inflexible source code, such as `User(name: "Ana", age: 30)` or
    /// `[1, 2, 3]`. Only the test runner shows arbitrary values (SPEC 12.2).
    pub fn show(&self) -> String {
        let mut out = String::new();
        self.write_to(&mut out);
        out
    }

    fn write_to(&self, out: &mut String) {
        match self {
            Value::Int(n) => {
                let _ = write!(out, "{}", format_int(n));
            }
            Value::Float(x) => out.push_str(&format_float(*x)),
            Value::String(text) => {
                out.push('"');
                for c in text.chars() {
                    match c {
                        '"' => out.push_str("\\\""),
                        '\\' => out.push_str("\\\\"),
                        '\n' => out.push_str("\\n"),
                        '\t' => out.push_str("\\t"),
                        '{' => out.push_str("\\{"),
                        c => out.push(c),
                    }
                }
                out.push('"');
            }
            Value::List(items) => {
                out.push('[');
                for (index, item) in items.iter().enumerate() {
                    if index > 0 {
                        out.push_str(", ");
                    }
                    item.write_to(out);
                }
                out.push(']');
            }
            Value::Dict(entries) => {
                out.push_str("dict::fromList([");
                for (index, (key, value)) in entries.iter().enumerate() {
                    if index > 0 {
                        out.push_str(", ");
                    }
                    out.push_str("Entry(key: ");
                    key.write_to(out);
                    out.push_str(", value: ");
                    value.write_to(out);
                    out.push(')');
                }
                out.push_str("])");
            }
            Value::Set(items) => {
                out.push_str("set::fromList([");
                for (index, item) in items.iter().enumerate() {
                    if index > 0 {
                        out.push_str(", ");
                    }
                    item.write_to(out);
                }
                out.push_str("])");
            }
            Value::Data(data) => {
                out.push_str(&data.constructor);
                if data.fields.is_empty() {
                    return;
                }
                out.push('(');
                let positional = matches!(&*data.type_name, "Option" | "Result");
                for (index, (name, value)) in data.field_names.iter().zip(&data.fields).enumerate()
                {
                    if index > 0 {
                        out.push_str(", ");
                    }
                    if !positional {
                        out.push_str(name);
                        out.push_str(": ");
                    }
                    value.write_to(out);
                }
                out.push(')');
            }
            Value::Function(function) => match &**function {
                Function::Native(native) => {
                    let _ = write!(out, "<fn {}::{}>", native.module, native.name);
                }
                Function::Closure(_) => out.push_str("<fn>"),
            },
        }
    }
}

/// An `Int` in canonical form: `_` every three digits from five digits on (SPEC 2.5). This is
/// how `int::toString` does NOT write numbers (it writes plain digits); it is only used by
/// [`Value::show`], so test failures read like source code.
fn format_int(n: &BigInt) -> String {
    let digits = n.magnitude().to_string();
    let sign = if n.sign() == num_bigint::Sign::Minus {
        "-"
    } else {
        ""
    };
    if digits.len() < 5 {
        return format!("{sign}{digits}");
    }
    let mut grouped = String::new();
    for (index, c) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            grouped.push('_');
        }
        grouped.push(c);
    }
    format!("{sign}{grouped}")
}

/// A float with at least one digit after the point and no trailing zeros: `1.0`, `2.5`.
/// `float::toString` uses the same format.
pub fn format_float(x: f64) -> String {
    // `-0.0` never prints: Float has one zero (SPEC 3.1).
    let x = x + 0.0;
    let text = format!("{x}");
    if text.contains('.') || text.contains('e') || text.contains("inf") || text.contains("NaN") {
        text
    } else {
        format!("{text}.0")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn float_has_one_zero() {
        let Value::Float(made) = Value::finite(-0.0) else {
            panic!("not a float");
        };
        assert!(made.is_sign_positive());
        // Even a `-0.0` that was built without `finite` agrees with `0.0`.
        assert_eq!(Value::Float(-0.0), Value::Float(0.0));
        assert_eq!(Value::Float(-0.0).cmp(&Value::Float(0.0)), Ordering::Equal);
        assert_eq!(format_float(-0.0), "0.0");
        assert_eq!(Value::Float(-0.0).show(), "0.0");
        assert_eq!(Value::float(-0.0).map(|v| v.show()), Ok("0.0".to_string()));
    }

    #[test]
    fn show_writes_source_code() {
        let user = Value::data(
            "User",
            "User",
            &["name", "email"],
            vec![Value::string("Ana"), Value::none()],
        );
        assert_eq!(user.show(), "User(name: \"Ana\", email: None)");
        assert_eq!(Value::some(Value::int(1)).show(), "Some(1)");
        assert_eq!(Value::int(1_234_567).show(), "1_234_567");
        assert_eq!(Value::int(-1000).show(), "-1000");
        assert_eq!(Value::Float(2.0).show(), "2.0");
        let list = Value::List(Vector::from(vec![Value::int(1), Value::string("a\"b")]));
        assert_eq!(list.show(), "[1, \"a\\\"b\"]");
    }

    #[test]
    fn values_compare_structurally() {
        assert_eq!(Value::some(Value::int(1)), Value::some(Value::int(1)));
        assert_ne!(Value::some(Value::int(1)), Value::none());
        assert!(Value::int(2) > Value::int(1));
        assert_eq!(Value::bool(true).as_bool(), Ok(true));
    }

    #[test]
    fn floats_are_always_finite() {
        assert!(Value::float(f64::INFINITY).is_err());
        assert!(Value::float(1.5).is_ok());
    }
}
