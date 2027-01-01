//! Execution of inflexible programs: a tree-walking interpreter.
//!
//! - [`load`] reads the entry file and every module it imports, parses and resolves them
//!   (both done by `inflexible-types`) and returns a [`Program`], or the compile errors per
//!   file.
//! - [`run_main`] runs `pub fn main(...) -> Unit` with the capabilities it asks for;
//!   [`call_function`] runs any function, and [`run_test`] runs a test with its own fake
//!   capabilities (used by the test runners).
//! - The outside world is reached through a [`Host`]; the standard library is implemented in
//!   Rust (`stdlib`) on top of [`native`].
//!
//! Every backend implements [`Backend`], so a future bytecode VM can replace the tree-walker
//! without touching the front end.

pub mod fake;
pub mod fatal;
pub mod host;
pub mod http;
mod interp;
pub mod ir;
pub mod native;
pub mod random;
pub mod stdlib;
pub mod value;

pub use fatal::Fatal;
pub use host::{
    BufferedHost, FIXED_NOW, FIXED_ZONE, Host, ProcessOutput, SystemHost, no_processes_in_tests,
};
pub use http::{HttpRequest, HttpResponse, no_network_in_tests};
pub use inflexible_types::{FileErrors, SourceProvider, load, require_main};
pub use ir::Program;
/// The type of [`Host::now`], re-exported so hosts do not need their own dependency on `jiff`.
pub use jiff::Timestamp;
pub use random::{FIXED_SEED, Generator};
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

/// Default maximum depth of non-tail calls, the same in every host (the CLI and the browser).
///
/// The interpreter keeps its frames and pending work on the heap (decision 0019), so this only
/// bounds memory: a level of plain recursion such as `n + f(n - 1)` takes about 250 bytes in
/// WebAssembly and twice as much natively, so a recursion that runs into this limit (often an
/// infinite one) stops after using about half a gigabyte.
pub const MAX_DEPTH: usize = 2_000_000;

/// Default maximum number of native callbacks in progress at once: calls from a native function
/// back into the program, nested inside each other, such as a comparison function passed to
/// `list::sort` that sorts again. Each one keeps a few native frames alive, and a web page cannot
/// enlarge its stack, so this limit is chosen to fit in the stack of a browser's Web Worker
/// (decision 0019). `map`, `filter`, `find`, `fold` and `each` of `list`, `option::map`,
/// `result::map` and `result::mapError` are not limited by it: past a few nested callbacks the
/// interpreter runs them itself, without native stack.
pub const MAX_CALLBACK_DEPTH: usize = 200;

/// Limits for a run. The depth limits end the run with the fatal error "stack overflow"; the
/// step limit with "the program ran too long".
#[derive(Debug, Clone)]
pub struct RunOptions {
    /// Maximum depth of non-tail calls. Tail calls do not count.
    pub max_depth: usize,
    /// Maximum number of native callbacks in progress at once (they also count towards
    /// `max_depth`). With 0, native functions cannot call back into the program at all, except
    /// those the interpreter runs itself (see [`MAX_CALLBACK_DEPTH`]).
    pub max_callback_depth: usize,
    /// Maximum number of steps of the machine for each call (a run of `main`, or one test), or
    /// `None` for no limit. A step is one evaluation or return of a value in the interpreter, so
    /// a loop written as tail recursion that never ends uses steps without using depth. Used by
    /// the playground exercises, so that an infinite loop ends with an error.
    pub max_steps: Option<u64>,
}

impl Default for RunOptions {
    fn default() -> Self {
        Self {
            max_depth: MAX_DEPTH,
            max_callback_depth: MAX_CALLBACK_DEPTH,
            max_steps: None,
        }
    }
}

/// Runs `pub fn main(...) -> Unit` of the entry module, with the capabilities it asks for as
/// parameters (`console: Console`, `clock: Clock`...): they are the way into `host`, and the
/// program can only reach the world through them (decision 0029).
pub fn run_main(program: &Program, host: &mut dyn Host, options: &RunOptions) -> Result<(), Fatal> {
    let entry = &program.modules[program.entry as usize];
    let path = entry.path.as_str();
    // Running a file that is not a program (a library module, say) is the user's mistake, not a
    // bug in inflexible: these errors are not `internal`.
    let Some(&main) = entry.functions.get("main") else {
        return Err(Fatal::new(format!(
            "`{}` has no `pub fn main` (taking the capabilities it uses)",
            program.source(path).map_or(path, |source| source.name())
        ))
        .at(path, inflexible_syntax::Span::empty(0)));
    };
    if !entry.public.contains("main") {
        let span = program.functions[main as usize].span;
        return Err(Fatal::new("`main` must be `pub`").at(path, span));
    }
    let args = capabilities(program, path, "main");
    let mut interp = interp::Interp::new(program, host, options);
    interp.call_top_level(main, args).map(|_| ())
}

/// The capabilities the `pub` function `name` of `module` asks for, in the order of its
/// parameters, as the values to call it with: what the host gives `main` (SPEC 4.10). Empty when
/// it asks for none. A test asks for none: it builds its own fakes (decision 0032).
pub fn capabilities(program: &Program, module: &str, name: &str) -> Vec<Value> {
    program
        .module_id(module)
        .and_then(|id| program.modules[id as usize].capabilities.get(name))
        .map(|names| {
            names
                .iter()
                .map(|name| stdlib::capability::capability(name))
                .collect()
        })
        .unwrap_or_default()
}

fn find_function(program: &Program, module: &str, name: &str) -> Result<ir::FunctionId, Fatal> {
    let Some(module_id) = program.module_id(module) else {
        return Err(Fatal::new(format!("there is no module `{module}`")));
    };
    program.modules[module_id as usize]
        .functions
        .get(name)
        .copied()
        .ok_or_else(|| Fatal::new(format!("module `{module}` has no function `{name}`")))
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
    let function = find_function(program, module, name)?;
    let mut interp = interp::Interp::new(program, host, options);
    interp.call_top_level(function, args)
}

/// Runs the test `name` of the module `module` (`tests::userTest` for `tests/userTest.ifx`),
/// which takes no parameters: it builds the fake capabilities it uses with the `test` module
/// (decision 0032). The fakes live and die with this call. A test that returned `Ok` fails when
/// a configured exchange, command or random number was never used, so the result is then an
/// `Err` with the message of the fake.
pub fn run_test(
    program: &Program,
    module: &str,
    name: &str,
    host: &mut dyn Host,
    options: &RunOptions,
) -> Result<Value, Fatal> {
    use crate::native::Context as _;
    let function = find_function(program, module, name)?;
    let mut interp = interp::Interp::new(program, host, options);
    let result = interp.call_top_level(function, Vec::new())?;
    let passed =
        matches!(result.as_result(), Ok(Ok(Value::Data(data))) if &*data.type_name == "Unit");
    if passed && let Some(message) = interp.fakes().unused() {
        return Ok(Value::err(Value::string(message)));
    }
    Ok(result)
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
