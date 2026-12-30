//! The interface between the interpreter and the standard library modules written in Rust.
//!
//! Each stdlib module is a [`NativeModule`]: its functions, constants and types. The interpreter
//! looks modules up by name when resolving `import`s, and calls native functions through
//! [`NativeFunction::function`], passing a [`Context`] so higher-order functions (`list::map`)
//! can call back into the program.

use crate::fatal::Fatal;
use crate::host::Host;
use crate::value::Value;

/// What a native function can do besides computing with its arguments.
pub trait Context {
    /// Calls a function value (a closure of the program or another native function).
    fn call(&mut self, function: &Value, args: Vec<Value>) -> Result<Value, Fatal>;
    /// The outside world: output, input, files, environment.
    fn host(&mut self) -> &mut dyn Host;
}

/// Signature of every native function. The interpreter checks the number of arguments before
/// calling, so `args.len() == arity`.
pub type NativeFn = fn(&mut dyn Context, Vec<Value>) -> Result<Value, Fatal>;

#[derive(Debug)]
pub struct NativeFunction {
    /// The module, such as `list`.
    pub module: &'static str,
    /// The function name, such as `map`.
    pub name: &'static str,
    pub arity: usize,
    /// Whether the first parameter is the module's own type (`String` for `string::trim`).
    /// Such a function is called as a method, `text.trim()`, and never as `string::trim(text)`
    /// (decision 0015).
    pub method: bool,
    pub function: NativeFn,
}

/// A constant of a native module, such as `float::pi`.
#[derive(Debug)]
pub struct NativeConstant {
    pub name: &'static str,
    pub value: fn() -> Value,
}

/// A type defined by a native module, such as `order::Order`.
#[derive(Debug)]
pub struct NativeType {
    pub name: &'static str,
    /// Constructors with their field names, such as `("Entry", &["key", "value"])`.
    pub constructors: &'static [(&'static str, &'static [&'static str])],
}

#[derive(Debug)]
pub struct NativeModule {
    /// The import name, such as `list`.
    pub name: &'static str,
    pub functions: &'static [NativeFunction],
    pub constants: &'static [NativeConstant],
    /// At most one (SPEC 4.1).
    pub types: &'static [NativeType],
    /// Whether the module can only be imported by files inside `tests/` (the `test` module).
    pub tests_only: bool,
}

impl NativeModule {
    pub fn function(&self, name: &str) -> Option<&'static NativeFunction> {
        self.functions.iter().find(|function| function.name == name)
    }

    pub fn constant(&self, name: &str) -> Option<&'static NativeConstant> {
        self.constants.iter().find(|constant| constant.name == name)
    }
}

/// Types available everywhere without import (SPEC 3.1). Field names of positional prelude
/// constructors match [`Value::some`], [`Value::ok`] and [`Value::err`].
pub const PRELUDE_TYPES: &[NativeType] = &[
    NativeType {
        name: "Bool",
        constructors: &[("True", &[]), ("False", &[])],
    },
    NativeType {
        name: "Unit",
        constructors: &[("Unit", &[])],
    },
    NativeType {
        name: "Option",
        constructors: &[("Some", &["value"]), ("None", &[])],
    },
    NativeType {
        name: "Result",
        constructors: &[("Ok", &["value"]), ("Err", &["error"])],
    },
];
