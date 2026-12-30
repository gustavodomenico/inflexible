//! The standard library modules implemented in Rust (SPEC 13).
//!
//! Each submodule defines one `pub static MODULE: NativeModule`. [`module`] finds a module by
//! its import name.
//!
//! `resource` is not here: `resource::text` needs its argument embedded at compile time, so it
//! belongs to the loader, not to the runtime library.

use num_bigint::{BigInt, Sign};
use num_traits::ToPrimitive;

use crate::fatal::Fatal;
use crate::native::{NativeFn, NativeFunction, NativeModule};
use crate::value::Value;

pub mod dict;
pub mod entry;
pub mod env;
pub mod file;
pub mod float;
pub mod int;
pub mod io;
pub mod list;
pub mod option;
pub mod order;
pub mod result;
pub mod set;
pub mod string;
pub mod test;

#[cfg(test)]
mod testing;

/// Every stdlib module, in alphabetical order.
pub static MODULES: &[&NativeModule] = &[
    &dict::MODULE,
    &entry::MODULE,
    &env::MODULE,
    &file::MODULE,
    &float::MODULE,
    &int::MODULE,
    &io::MODULE,
    &list::MODULE,
    &option::MODULE,
    &order::MODULE,
    &result::MODULE,
    &set::MODULE,
    &string::MODULE,
    &test::MODULE,
];

/// The stdlib module imported as `name`, if any.
pub fn module(name: &str) -> Option<&'static NativeModule> {
    MODULES.iter().copied().find(|module| module.name == name)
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
        assert!(module("resource").is_none());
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
