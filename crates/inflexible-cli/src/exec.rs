//! `inflexible run` and `inflexible test`: loading projects from disk and running them.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use inflexible_eval::{
    self as eval, FIXED_NOW, FIXED_SEED, FIXED_ZONE, Fatal, FileErrors, Generator, Host,
    HttpRequest, HttpResponse, ProcessOutput, Program, RunOptions, SourceProvider, SystemHost,
    Timestamp, Value,
};
use inflexible_syntax::{FILE_EXTENSION, SourceFile};

use crate::report::Reporter;
use crate::{collect_from_folder, is_source_file, plural, relative_path};

/// Stack of the thread that runs every command (the compiler, the formatter and the
/// interpreter). It only reserves address space: memory is committed as the stack grows.
///
/// The interpreter keeps the program's calls on the heap (decision 0019), so recursion depth no
/// longer depends on it (it used to be 1 GiB for 50,000 nested calls). Three things still recurse
/// on the native stack: native callbacks nested inside each other (at most
/// [`eval::MAX_CALLBACK_DEPTH`], about 3 KB each in release builds and 15 KB in debug builds),
/// parsing deeply nested source, and comparing, ordering or printing deeply nested values (about
/// 0.5 KB per level in release builds, 2 KB in debug builds). The last one is not bounded by the
/// interpreter, and programs can build values a million levels deep, so this stays large: values
/// nested up to about 500,000 levels can be compared in release builds.
pub const STACK_SIZE: usize = 256 * 1024 * 1024;

/// Exit code when the program does not compile.
const EXIT_COMPILE_ERROR: u8 = 1;
/// Exit code when the program aborts with a fatal runtime error.
const EXIT_FATAL_ERROR: u8 = 2;
/// Exit code when inflexible itself panics (a bug in inflexible).
const EXIT_INTERNAL_ERROR: u8 = 101;
// A program that runs to its end exits with the code it set with `process.setExitCode`, 0 by
// default (decision 0030). The three codes above only happen when it does not run to its end.

fn run_options() -> RunOptions {
    RunOptions::default()
}

/// A project on disk: module sources are read from `root/<path>`.
pub(crate) struct Project {
    root: PathBuf,
}

impl Project {
    pub(crate) fn new(root: &Path) -> Self {
        Self {
            root: root.to_path_buf(),
        }
    }

    /// How a root-relative path is shown to the user: relative to the current folder, as it
    /// was typed (`examples/types/records/user.ifx`).
    fn display(&self, path: &str) -> String {
        if self.root.as_os_str().is_empty() || self.root == Path::new(".") {
            path.to_string()
        } else {
            self.root.join(path).display().to_string()
        }
    }

    /// `source` renamed with its display path.
    fn displayed(&self, source: &SourceFile) -> SourceFile {
        SourceFile::new(self.display(source.name()), source.text())
    }
}

impl SourceProvider for Project {
    fn read(&self, path: &str) -> Option<String> {
        fs::read_to_string(self.root.join(path)).ok()
    }
}

/// Runs `task` on a thread with a [`STACK_SIZE`] stack and returns its exit code.
///
/// Every command runs this way, not only `run` and `test`: the parser, the type checker and the
/// formatter recurse on deeply nested source, and `check` or `fmt` must not overflow on a file
/// that `run` accepts.
pub(crate) fn on_big_stack(task: impl FnOnce() -> ExitCode + Send + 'static) -> ExitCode {
    let spawned = std::thread::Builder::new()
        .name("inflexible".to_string())
        .stack_size(STACK_SIZE)
        .spawn(task);
    match spawned {
        // A panic has already been printed by the panic hook.
        Ok(handle) => handle.join().unwrap_or(ExitCode::from(EXIT_INTERNAL_ERROR)),
        Err(error) => {
            eprintln!("inflexible: cannot start the interpreter: {error}");
            ExitCode::FAILURE
        }
    }
}

// ----- run -------------------------------------------------------------------------------

/// `inflexible run <file.ifx> [args...]`: compiles the project whose root is the folder of
/// `file` and runs its `main`.
pub fn run(file: &str, args: &[&str]) -> ExitCode {
    let path = Path::new(file);
    if path.is_dir() {
        eprintln!(
            "inflexible: {file} is a folder: `run` takes the .{FILE_EXTENSION} file of `main`"
        );
        return ExitCode::FAILURE;
    }
    if !path.is_file() {
        eprintln!("inflexible: {file} does not exist");
        return ExitCode::FAILURE;
    }
    if !is_source_file(path) {
        eprintln!("inflexible: {file} is not a .{FILE_EXTENSION} file");
        return ExitCode::FAILURE;
    }
    let root = path.parent().unwrap_or(Path::new(""));
    let entry = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let project = Project::new(root);
    let args: Vec<String> = args.iter().map(|arg| arg.to_string()).collect();
    ExitCode::from(run_entry(&project, &entry, args))
}

fn run_entry(project: &Project, entry: &str, args: Vec<String>) -> u8 {
    let reporter = Reporter::stderr();
    let program = match eval::load(entry, project) {
        Ok(program) => program,
        Err(errors) => {
            report_compile_errors(&reporter, project, &project.display(entry), &errors);
            return EXIT_COMPILE_ERROR;
        }
    };
    let mut host = SystemHost::new(args);
    match eval::run_main(&program, &mut host, &run_options()) {
        Ok(()) => host.exit_code,
        Err(fatal) => {
            report_fatal(&reporter, project, &program, &fatal);
            EXIT_FATAL_ERROR
        }
    }
}

/// Renders every compile error, followed by `found N errors in M files`. `what` is the file or
/// folder that was loaded, shown if there is nothing else to say.
pub(crate) fn report_compile_errors(
    reporter: &Reporter,
    project: &Project,
    what: &str,
    errors: &[FileErrors],
) {
    let mut count = 0;
    for file in errors {
        count += file.diagnostics.len();
        if let Err(error) = reporter.emit(&project.displayed(&file.source), &file.diagnostics) {
            eprintln!("inflexible: could not print diagnostics: {error}");
        }
    }
    if count == 0 {
        eprintln!("inflexible: could not load {what}");
    } else {
        eprintln!(
            "found {} in {}",
            plural(count, "error"),
            plural(errors.len(), "file")
        );
    }
}

fn report_fatal(reporter: &Reporter, project: &Project, program: &Program, fatal: &Fatal) {
    let source = fatal.location.as_ref().and_then(|(module, span)| {
        program
            .source(module)
            .map(|source| (project.displayed(source), *span))
    });
    let mut notes = Vec::new();
    let trace = trace_text(project, program, fatal, "\n");
    if !trace.is_empty() {
        notes.push(trace);
    }
    if fatal.internal {
        notes.push(format!("note: {INTERNAL_NOTE}"));
    }
    let title = format!("fatal error: {}", fatal.message);
    let location = source.as_ref().map(|(source, span)| (source, *span));
    if let Err(error) = reporter.emit_error(&title, location, notes) {
        eprintln!("inflexible: {title}");
        eprintln!("inflexible: could not print the error location: {error}");
    }
}

/// The stack trace of `fatal`, one line per call joined by `separator`, with locations as
/// `file:line:column` paths relative to the current folder; empty when it has none.
fn trace_text(project: &Project, program: &Program, fatal: &Fatal, separator: &str) -> String {
    let lines: Vec<String> = fatal
        .trace_lines(program)
        .iter()
        .map(|line| {
            let at = line.location.as_ref().and_then(|(module, span)| {
                let source = program.source(module)?;
                let at = source.location(span.start);
                Some(format!(
                    "{}:{}:{}",
                    project.display(source.name()),
                    at.line,
                    at.column
                ))
            });
            line.describe(at.as_deref())
        })
        .collect();
    lines.join(separator)
}

/// Shown with fatal errors that the compiler is meant to prevent (a value of the wrong type, a
/// `match` that misses a case): a program that compiles cannot reach them.
const INTERNAL_NOTE: &str =
    "the compiler is meant to prevent this error, so it is a bug in inflexible; please report it";

// ----- test ------------------------------------------------------------------------------

/// The outcome of one test.
enum Outcome {
    Pass,
    /// The reason, possibly on several lines.
    Fail(String),
}

/// A host for tests: output and error output are captured (and shown only when the test
/// fails), there is no input, files and environment variables are the real ones, the clock is
/// fixed at 2000-01-01T00:00:00Z in UTC and random numbers come from a fixed seed, so no test
/// depends on when or where it runs (decisions 0017 and 0030). Other programs cannot be run, no
/// request reaches the network (decision 0031), and the exit code a test sets is ignored.
struct TestHost {
    output: String,
    errors: String,
    system: SystemHost,
    random: Generator,
}

impl Default for TestHost {
    fn default() -> Self {
        Self {
            output: String::new(),
            errors: String::new(),
            system: SystemHost::default(),
            random: Generator::from_seed(FIXED_SEED),
        }
    }
}

impl Host for TestHost {
    fn print(&mut self, text: &str) {
        self.output.push_str(text);
        self.output.push('\n');
    }

    fn print_error(&mut self, text: &str) {
        self.errors.push_str(text);
        self.errors.push('\n');
    }

    fn read_line(&mut self) -> Option<String> {
        None
    }

    fn read_file(&mut self, path: &str) -> Result<String, String> {
        self.system.read_file(path)
    }

    fn write_file(&mut self, path: &str, content: &str) -> Result<(), String> {
        self.system.write_file(path, content)
    }

    fn args(&self) -> Vec<String> {
        Vec::new()
    }

    fn variable(&self, name: &str) -> Option<String> {
        self.system.variable(name)
    }

    fn now(&self) -> Timestamp {
        FIXED_NOW
    }

    fn zone(&self) -> String {
        FIXED_ZONE.to_string()
    }

    fn random(&mut self) -> &mut Generator {
        &mut self.random
    }

    fn set_exit_code(&mut self, _code: u8) {}

    fn run_process(&mut self, command: &str, _args: &[String]) -> Result<ProcessOutput, String> {
        Err(eval::no_processes_in_tests(command))
    }

    fn send_http(&mut self, request: &HttpRequest) -> Result<HttpResponse, String> {
        Err(eval::no_network_in_tests(request))
    }
}

/// `inflexible test [project]`: runs every public function of every `.ifx` file under
/// `<project>/tests/` (SPEC 12.2).
pub fn test(project_folder: &str) -> ExitCode {
    let root = Path::new(project_folder);
    let tests_folder = root.join("tests");
    if !tests_folder.is_dir() {
        eprintln!("inflexible: {} does not exist", tests_folder.display());
        return ExitCode::FAILURE;
    }
    let mut files = Vec::new();
    if let Err(message) = collect_from_folder(&tests_folder, &mut files) {
        eprintln!("inflexible: {message}");
        return ExitCode::FAILURE;
    }
    let mut entries: Vec<String> = files
        .iter()
        .filter_map(|file| relative_path(root, file))
        .collect();
    entries.sort();
    let project = Project::new(root);
    ExitCode::from(run_tests(&project, &entries))
}

fn run_tests(project: &Project, entries: &[String]) -> u8 {
    let reporter = Reporter::stderr();
    let options = run_options();
    let (mut passed, mut failed, mut broken) = (0, 0, 0);
    for entry in entries {
        let program = match eval::load(entry, project) {
            Ok(program) => program,
            Err(errors) => {
                report_compile_errors(&reporter, project, &project.display(entry), &errors);
                println!("FAIL {entry} (does not compile)");
                broken += 1;
                continue;
            }
        };
        let module = eval::entry_module(&program);
        for name in eval::public_functions(&program, &module) {
            let mut host = TestHost::default();
            // A test takes the capabilities it asks for, as `main` does (SPEC 12.2).
            let capabilities = eval::capabilities(&program, &module, &name);
            let result =
                eval::call_function(&program, &module, &name, capabilities, &mut host, &options);
            match outcome(result, |fatal| describe_fatal(project, &program, fatal)) {
                Outcome::Pass => {
                    passed += 1;
                    println!("PASS {entry} {name}");
                }
                Outcome::Fail(reason) => {
                    failed += 1;
                    println!("FAIL {entry} {name}");
                    for line in reason.lines() {
                        println!("  {line}");
                    }
                    for (title, text) in [("output", &host.output), ("error output", &host.errors)]
                    {
                        if !text.is_empty() {
                            println!("  {title}:");
                            for line in text.lines() {
                                println!("    {line}");
                            }
                        }
                    }
                }
            }
        }
    }
    let mut summary = format!("{passed} passed, {failed} failed");
    if broken > 0 {
        summary.push_str(&format!(", {} did not compile", plural(broken, "file")));
    }
    println!("{summary}");
    if failed > 0 || broken > 0 { 1 } else { 0 }
}

/// A test passes when it returns `Ok(Unit)`.
fn outcome(result: Result<Value, Fatal>, describe_fatal: impl FnOnce(&Fatal) -> String) -> Outcome {
    let value = match result {
        Ok(value) => value,
        Err(fatal) => return Outcome::Fail(describe_fatal(&fatal)),
    };
    match value.as_result() {
        Ok(Ok(inner)) if is_unit(inner) => Outcome::Pass,
        Ok(Err(Value::String(message))) => Outcome::Fail(message.to_string()),
        Ok(Err(error)) => Outcome::Fail(error.show()),
        Ok(Ok(_)) | Err(_) => Outcome::Fail(format!(
            "a test must return Result(Unit, String), but it returned {}",
            value.show()
        )),
    }
}

fn is_unit(value: &Value) -> bool {
    matches!(value, Value::Data(data) if &*data.type_name == "Unit")
}

/// A fatal error on one or two lines: the message, where it happened and the internal note.
fn describe_fatal(project: &Project, program: &Program, fatal: &Fatal) -> String {
    let mut text = format!("fatal error: {}", fatal.message);
    if let Some((module, span)) = &fatal.location
        && let Some(source) = program.source(module)
    {
        let at = source.location(span.start);
        text.push_str(&format!(
            " at {}:{}:{}",
            project.display(source.name()),
            at.line,
            at.column
        ));
    }
    let trace = trace_text(project, program, fatal, "\n");
    if !trace.is_empty() {
        text.push('\n');
        text.push_str(&trace);
    }
    if fatal.internal {
        text.push_str(&format!("\nnote: {INTERNAL_NOTE}"));
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_paths_are_relative_to_the_current_folder() {
        assert_eq!(Project::new(Path::new("")).display("user.ifx"), "user.ifx");
        assert_eq!(Project::new(Path::new(".")).display("user.ifx"), "user.ifx");
        assert_eq!(
            Project::new(Path::new("examples/types/records")).display("tests/userTest.ifx"),
            "examples/types/records/tests/userTest.ifx"
        );
    }

    fn describe(fatal: &Fatal) -> String {
        format!("fatal error: {}", fatal.message)
    }

    #[test]
    fn tests_pass_only_with_ok_unit() {
        let check = |result| matches!(outcome(result, describe), Outcome::Pass);
        assert!(check(Ok(Value::ok(Value::unit()))));
        assert!(!check(Ok(Value::ok(Value::int(1)))));
        assert!(!check(Ok(Value::err(Value::string("boom")))));
        assert!(!check(Ok(Value::unit())));
        assert!(!check(Err(Fatal::new("division by zero"))));
    }

    #[test]
    fn failed_tests_show_the_error_message() {
        let reason = |result| match outcome(result, describe) {
            Outcome::Pass => String::new(),
            Outcome::Fail(reason) => reason,
        };
        assert_eq!(reason(Ok(Value::err(Value::string("boom")))), "boom");
        assert_eq!(reason(Ok(Value::err(Value::int(3)))), Value::int(3).show());
        assert_eq!(
            reason(Err(Fatal::new("division by zero"))),
            "fatal error: division by zero"
        );
    }
}
