//! Execution of inflexible programs: a tree-walking interpreter.
//!
//! - [`load`] reads the entry file and every module it imports, parses them and prepares a
//!   [`Program`], reporting compile errors per file.
//! - [`run_main`] runs `pub fn main() -> Unit`; [`call_function`] runs any function (used by the
//!   test runner).
//! - The outside world is reached through a [`Host`]; the standard library is implemented in
//!   Rust (`stdlib`) on top of [`native`].
//!
//! Every backend implements [`Backend`], so a future bytecode VM can replace the tree-walker
//! without touching the front end.

pub mod fatal;
pub mod host;
mod interp;
pub mod ir;
mod loader;
mod lower;
pub mod native;
pub mod stdlib;
pub mod value;

use inflexible_syntax::{Diagnostic, SourceFile};

pub use fatal::Fatal;
pub use host::{BufferedHost, Host, SystemHost};
pub use ir::Program;
pub use value::Value;

/// Contract shared by every execution backend.
pub trait Backend {
    /// Program representation consumed by the backend.
    type Program;
    /// Error reported when execution aborts (fatal runtime errors such as division by zero).
    type Error;

    /// Runs the program's `main` function to completion.
    fn run(&mut self, program: &Self::Program) -> Result<(), Self::Error>;
}

/// Where module sources come from. Paths are relative to the project root and use `/`:
/// `main.ifx`, `geometry/shape.ifx`, `tests/userTest.ifx`.
pub trait SourceProvider {
    fn read(&self, path: &str) -> Option<String>;
}

/// An in-memory project: file path to source text.
impl SourceProvider for std::collections::BTreeMap<String, String> {
    fn read(&self, path: &str) -> Option<String> {
        self.get(path).cloned()
    }
}

/// The compile errors of one file.
#[derive(Debug)]
pub struct FileErrors {
    pub source: SourceFile,
    pub diagnostics: Vec<Diagnostic>,
}

/// Limits for a run.
#[derive(Debug, Clone)]
pub struct RunOptions {
    /// Maximum depth of non-tail calls before the run aborts with "stack overflow". Tail calls
    /// do not count.
    pub max_depth: usize,
}

impl Default for RunOptions {
    fn default() -> Self {
        Self { max_depth: 10_000 }
    }
}

/// Loads the program whose entry file is `entry` (a path relative to the project root), with
/// every module it imports.
pub fn load(entry: &str, sources: &dyn SourceProvider) -> Result<Program, Vec<FileErrors>> {
    lower::lower(loader::load(entry, sources))
}

/// Runs `pub fn main() -> Unit` of the entry module.
pub fn run_main(program: &Program, host: &mut dyn Host, options: &RunOptions) -> Result<(), Fatal> {
    let entry = &program.modules[program.entry as usize];
    let path = entry.path.as_str();
    let Some(&main) = entry.functions.get("main") else {
        return Err(Fatal::type_error(format!(
            "`{}` has no `pub fn main() -> Unit`",
            program.source(path).map_or(path, |source| source.name())
        ))
        .at(path, inflexible_syntax::Span::empty(0)));
    };
    if !entry.public.contains("main") {
        let span = program.functions[main as usize].span;
        return Err(Fatal::type_error("`main` must be `pub`").at(path, span));
    }
    let mut interp = interp::Interp::new(program, host, options.max_depth);
    interp.call_top_level(main, Vec::new()).map(|_| ())
}

/// Calls the function `name` of the module `module` (a module path such as `user`, or
/// `tests::userTest` for `tests/userTest.ifx`) with `args`.
pub fn call_function(
    program: &Program,
    module: &str,
    name: &str,
    args: Vec<Value>,
    host: &mut dyn Host,
    options: &RunOptions,
) -> Result<Value, Fatal> {
    let Some(module_id) = program.module_id(module) else {
        return Err(Fatal::new(format!("there is no module `{module}`")));
    };
    let Some(&function) = program.modules[module_id as usize].functions.get(name) else {
        return Err(Fatal::new(format!(
            "module `{module}` has no function `{name}`"
        )));
    };
    let mut interp = interp::Interp::new(program, host, options.max_depth);
    interp.call_top_level(function, args)
}

/// The module path of the entry file, such as `main` or `tests::userTest`.
pub fn entry_module(program: &Program) -> String {
    program
        .modules
        .get(program.entry as usize)
        .map(|module| module.path.clone())
        .unwrap_or_default()
}

/// The names of the public functions of `module`, in alphabetical order (the tests of a test
/// file, SPEC 12.2).
pub fn public_functions(program: &Program, module: &str) -> Vec<String> {
    program
        .module_id(module)
        .map(|id| {
            program.modules[id as usize]
                .public
                .iter()
                .cloned()
                .collect()
        })
        .unwrap_or_default()
}

/// The tree-walking interpreter as a [`Backend`].
#[derive(Debug)]
pub struct TreeWalker<H: Host> {
    pub host: H,
    pub options: RunOptions,
}

impl<H: Host> TreeWalker<H> {
    pub fn new(host: H, options: RunOptions) -> Self {
        Self { host, options }
    }
}

impl<H: Host> Backend for TreeWalker<H> {
    type Program = Program;
    type Error = Fatal;

    fn run(&mut self, program: &Program) -> Result<(), Fatal> {
        run_main(program, &mut self.host, &self.options)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct NoopBackend;

    impl Backend for NoopBackend {
        type Program = ();
        type Error = ();

        fn run(&mut self, _program: &Self::Program) -> Result<(), Self::Error> {
            Ok(())
        }
    }

    #[test]
    fn backend_contract_is_implementable() {
        assert_eq!(NoopBackend.run(&()), Ok(()));
    }
}
