//! The standard library modules implemented in Rust (SPEC 13).
//!
//! Each submodule defines one `pub static MODULE: NativeModule`. [`module`] finds a module by
//! its import name.
//!
//! What the stdlib contains is declared once more, without implementations, in
//! `inflexible_types::stdlib`, which resolution uses. [`MODULES`] follows the same order, so the
//! IR's [`NativeId`]s index both; a test below checks that the two declarations match.
//!
//! `resource::load` needs its argument embedded at compile time: the compiler replaces the call
//! with the value of the file, so the function listed here is never run. `j.decode()` and
//! `r.decode()` are run by the interpreter itself, which knows the type at each call
//! (decision 0024).

use num_bigint::{BigInt, Sign};
use num_traits::ToPrimitive;

use crate::fatal::Fatal;
use crate::ir::NativeId;
use crate::native::{NativeConstant, NativeFn, NativeFunction, NativeModule};
use crate::value::Value;

pub mod capability;
pub mod clock;
pub mod console;
pub mod date;
pub mod decode;
pub mod dict;
pub mod document;
pub mod duration;
pub mod entry;
pub mod env;
pub mod files;
pub mod float;
pub mod http_method;
pub mod http_request;
pub mod http_response;
pub mod instant;
pub mod int;
pub mod json;
pub mod list;
pub mod net;
pub mod option;
pub mod order;
pub mod pair;
pub mod process;
pub mod process_output;
pub mod random;
pub mod regex;
pub mod regex_match;
pub mod resource;
pub mod result;
pub mod set;
pub mod string;
pub mod test;
pub mod time;
pub mod weekday;
pub mod zone;

#[cfg(test)]
mod testing;

/// Every stdlib module, in alphabetical order.
pub static MODULES: &[&NativeModule] = &[
    &clock::MODULE,
    &console::MODULE,
    &date::MODULE,
    &dict::MODULE,
    &duration::MODULE,
    &entry::MODULE,
    &env::MODULE,
    &files::MODULE,
    &float::MODULE,
    &http_method::MODULE,
    &http_request::MODULE,
    &http_response::MODULE,
    &instant::MODULE,
    &int::MODULE,
    &json::MODULE,
    &list::MODULE,
    &net::MODULE,
    &option::MODULE,
    &order::MODULE,
    &pair::MODULE,
    &process::MODULE,
    &process_output::MODULE,
    &random::MODULE,
    &regex::MODULE,
    &regex_match::MODULE,
    &resource::MODULE,
    &result::MODULE,
    &set::MODULE,
    &string::MODULE,
    &test::MODULE,
    &time::MODULE,
    &weekday::MODULE,
    &zone::MODULE,
];

/// The stdlib module imported as `name`, if any.
pub fn module(name: &str) -> Option<&'static NativeModule> {
    MODULES.iter().copied().find(|module| module.name == name)
}

/// The native function that a resolved program refers to by `id`.
pub fn function(id: NativeId) -> &'static NativeFunction {
    &MODULES[id.module as usize].functions[id.index as usize]
}

/// The native constant that a resolved program refers to by `id`.
pub fn constant(id: NativeId) -> &'static NativeConstant {
    &MODULES[id.module as usize].constants[id.index as usize]
}

// ----- Helpers shared by the modules ----------------------------------------------------------

/// Declares a native function of `module` that takes no receiver, called as `module::name(...)`.
const fn native(
    module: &'static str,
    name: &'static str,
    arity: usize,
    function: NativeFn,
) -> NativeFunction {
    NativeFunction {
        module,
        name,
        arity,
        method: false,
        function,
    }
}

/// Declares a native function whose first parameter is the module's type, called as a method:
/// `receiver.name(...)` (decision 0015). `arity` counts the receiver.
const fn method(
    module: &'static str,
    name: &'static str,
    arity: usize,
    function: NativeFn,
) -> NativeFunction {
    NativeFunction {
        module,
        name,
        arity,
        method: true,
        function,
    }
}

/// The arguments of a native function as an array, so they can be destructured by value. The
/// interpreter checks the arity before calling, so the error is only a safety net.
fn take<const N: usize>(args: Vec<Value>) -> Result<[Value; N], Fatal> {
    let count = args.len();
    <[Value; N]>::try_from(args)
        .map_err(|_| Fatal::type_error(format!("expected {N} arguments, found {count}")))
}

/// An `Int` used as a bound of `slice`: negative counts as 0, and anything past `len` is `len`.
fn clamp_index(n: &BigInt, len: usize) -> usize {
    if n.sign() == Sign::Minus {
        0
    } else {
        n.to_usize().map_or(len, |index| index.min(len))
    }
}

/// An `Int` used as a position (`at`, `update`): `None` when negative or not below `len`.
fn position(n: &BigInt, len: usize) -> Option<usize> {
    n.to_usize().filter(|&index| index < len)
}

/// The `[start, end)` range that `slice` keeps from a sequence of `len` elements.
fn slice_bounds(start: &BigInt, end: &BigInt, len: usize) -> (usize, usize) {
    let start = clamp_index(start, len);
    let end = clamp_index(end, len);
    (start, end.max(start))
}

/// How many constructors a type of the standard library has, or 1 for a type it does not know
/// (a project type: the interpreter knows those).
pub(crate) fn native_constructor_count(type_name: &str) -> usize {
    match type_name {
        "Bool" | "Option" | "Result" => 2,
        _ => MODULES
            .iter()
            .flat_map(|module| module.types)
            .find(|ty| ty.name == type_name)
            .map_or(1, |ty| ty.constructors.len()),
    }
}

/// The fields of `value`, which must have been built by the stdlib module of `type_name`, so
/// their number, order and types are known.
fn fields<'a>(value: &'a Value, type_name: &str) -> Result<&'a [Value], Fatal> {
    match value {
        Value::Data(data) if &*data.type_name == type_name => Ok(&data.fields),
        other => Err(Fatal::type_error(format!(
            "expected {type_name}, found {}",
            other.type_name()
        ))),
    }
}

/// A field of a date or time value as a machine integer. The modules only build values with
/// fields in range, so the error is only a safety net.
fn small<T: TryFrom<i64>>(field: &Value) -> Result<T, Fatal> {
    field
        .as_int()?
        .to_i64()
        .and_then(|n| T::try_from(n).ok())
        .ok_or_else(|| Fatal::type_error("a date or time field is out of range"))
}

/// The number written by `text`, which must be one or more ASCII digits (no sign, no `_`): the
/// fields of ISO 8601 dates and times.
fn digits(text: &str) -> Option<BigInt> {
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

/// The fatal error of date and time arithmetic whose result leaves the supported years
/// (decision 0017, SPEC 7.3).
fn out_of_range() -> Fatal {
    Fatal::new("date out of range: years go from 1 to 9999")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modules_are_sorted_and_unique() {
        let names: Vec<&str> = MODULES.iter().map(|module| module.name).collect();
        let mut sorted = names.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(names, sorted);
        assert!(module("list").is_some());
        assert!(module("resource").is_some());
    }

    #[test]
    fn functions_are_unique_per_module() {
        for module in MODULES {
            let mut names: Vec<&str> = module.functions.iter().map(|f| f.name).collect();
            let count = names.len();
            names.sort_unstable();
            names.dedup();
            assert_eq!(names.len(), count, "duplicate function in {}", module.name);
            for function in module.functions {
                assert_eq!(function.module, module.name);
            }
        }
    }

    /// Resolution reads `inflexible_types::stdlib` and the interpreter reads [`MODULES`]: they
    /// must declare the same modules, functions, constants and types, in the same order.
    #[test]
    fn implementations_match_the_declarations() {
        use inflexible_types::stdlib as declared;

        let names = |modules: Vec<&str>| modules.join(", ");
        assert_eq!(
            names(MODULES.iter().map(|m| m.name).collect()),
            names(declared::MODULES.iter().map(|m| m.name).collect())
        );
        let types = |types: &[crate::native::NativeType]| {
            types
                .iter()
                .map(|t| format!("{} {:?}", t.name, t.constructors))
                .collect::<Vec<_>>()
        };
        let declared_types = |types: &[declared::Type]| {
            types
                .iter()
                .map(|t| format!("{} {:?}", t.name, t.constructors))
                .collect::<Vec<_>>()
        };
        for (module, declaration) in MODULES.iter().zip(declared::MODULES) {
            let functions: Vec<_> = module
                .functions
                .iter()
                .map(|f| (f.name, f.arity, f.method))
                .collect();
            let declared_functions: Vec<_> = declaration
                .functions
                .iter()
                .map(|f| (f.name, f.arity, f.method))
                .collect();
            assert_eq!(
                functions, declared_functions,
                "functions of {}",
                module.name
            );
            let constants: Vec<&str> = module.constants.iter().map(|c| c.name).collect();
            let declared_constants: Vec<&str> =
                declaration.constants.iter().map(|c| c.name).collect();
            assert_eq!(
                constants, declared_constants,
                "constants of {}",
                module.name
            );
            assert_eq!(
                types(module.types),
                declared_types(declaration.types),
                "types of {}",
                module.name
            );
            assert_eq!(module.tests_only, declaration.tests_only, "{}", module.name);
        }
    }

    #[test]
    fn slice_bounds_clamp() {
        let big = BigInt::from(u128::MAX);
        assert_eq!(slice_bounds(&BigInt::from(-3), &BigInt::from(2), 5), (0, 2));
        assert_eq!(slice_bounds(&BigInt::from(1), &big, 5), (1, 5));
        assert_eq!(slice_bounds(&BigInt::from(4), &BigInt::from(2), 5), (4, 4));
        assert_eq!(position(&BigInt::from(-1), 5), None);
        assert_eq!(position(&BigInt::from(5), 5), None);
        assert_eq!(position(&BigInt::from(4), 5), Some(4));
    }
}
