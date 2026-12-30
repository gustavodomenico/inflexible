//! The program representation run by the interpreter: the resolved IR produced by
//! `inflexible-types` (decision 0016), plus the runtime handle of a function.

pub use inflexible_types::ir::*;

/// A function of the program as a runtime value: what [`crate::value::Closure`] points to.
/// The code itself lives in [`Program::functions`].
#[derive(Debug)]
pub struct Function {
    pub(crate) id: FunctionId,
}
