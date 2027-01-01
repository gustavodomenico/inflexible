//! WebAssembly bindings for the browser playground.
//!
//! The logic lives in plain Rust functions ([`check_json`], [`check_project_json`],
//! [`format_json`], [`run_json`], [`dump_ast`], [`version`]) so it can be unit tested natively; the
//! `#[wasm_bindgen]` exports are thin wrappers around them.
//!
//! [`check_json`] checks the syntax of one source text and returns JSON with this shape
//! (camelCase keys):
//!
//! ```ts
//! interface CheckResult { diagnostics: WasmDiagnostic[] }
//! interface WasmDiagnostic { message: string; help: string | null; primary: WasmLabel; secondary: WasmLabel[] }
//! interface WasmLabel {
//!   message: string;
//!   startLine: number; startColumn: number; endLine: number; endColumn: number;
//! }
//! ```
//!
//! [`check_project_json`] checks every file of a project (syntax, imports, name resolution and
//! types, without running anything) and returns one entry per file given (the `.ifx` files and the
//! resources in `resources/`), in the order given:
//!
//! ```ts
//! interface ProjectCheckResult {
//!   files: { file: string; diagnostics: WasmDiagnostic[] }[];
//!   error: string | null;  // the request itself was invalid
//! }
//! ```
//!
//! Formatting errors (SPEC 8) are among the diagnostics of `check_project_json`, after the other
//! errors of their file. [`format_json`] formats one source text and returns:
//!
//! ```ts
//! interface FormatResult {
//!   formatted: string | null;        // null when the text cannot be formatted
//!   diagnostics: WasmDiagnostic[];   // why: its syntax errors, or a comment with no place
//! }
//! ```
//!
//! [`test_run::run_tests_json`] runs the tests of a project and reports each case (decision 0025).
//!
//! [`run_json`] loads and runs a project, with a seed for its random numbers, and returns:
//!
//! ```ts
//! type RunResult =
//!   | { status: "ok"; output: OutputLine[]; exitCode: number }
//!   | { status: "compileError"; diagnostics: (WasmDiagnostic & { file: string })[] }
//!   | { status: "fatalError"; output: OutputLine[]; message: string; internal: boolean;
//!       location: WasmLocation | null; trace: TraceLine[] };
//! interface OutputLine { text: string; error: boolean }  // error: printed with printError
//! interface WasmLocation {
//!   file: string; startLine: number; startColumn: number; endLine: number; endColumn: number;
//! }
//! // A line of a stack trace: `text`, then " at " and the location when there is one, then
//! // `after` (", repeated 12 times", or empty).
//! interface TraceLine { text: string; location: WasmLocation | null; after: string }
//! ```
//!
//! Lines and columns are 1-based. Columns count UTF-16 code units, which is what Monaco expects,
//! and the end position is exclusive. Empty spans are reported as-is (`endColumn == startColumn`).

pub mod test_run;

use std::collections::BTreeMap;

use inflexible_eval::{
    BufferedHost, Fatal, FileErrors, Generator, Host, HttpRequest, HttpResponse, ProcessOutput,
    Program, RunOptions, SourceProvider, Timestamp,
};
use inflexible_syntax::{Diagnostic, FILE_EXTENSION, Label, SourceFile, Span, ast, parse_file};
use serde::{Deserialize, Serialize};
use wasm_bindgen::prelude::wasm_bindgen;

/// Name given to the playground buffer. It never reaches the output.
const FILE_NAME: &str = "main.ifx";

/// The result of checking a source text.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckResult {
    pub diagnostics: Vec<WasmDiagnostic>,
}

/// A [`Diagnostic`] with editor positions instead of byte offsets.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WasmDiagnostic {
    pub message: String,
    pub help: Option<String>,
    pub primary: WasmLabel,
    pub secondary: Vec<WasmLabel>,
}

/// A [`Label`] with 1-based lines and UTF-16 columns; the end is exclusive.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WasmLabel {
    pub message: String,
    pub start_line: usize,
    pub start_column: usize,
    pub end_line: usize,
    pub end_column: usize,
}

/// One file of a project to check or run: a path relative to the project root (`user.ifx`,
/// `tests/userTest.ifx`, `resources/config.yaml`) and its text.
#[derive(Debug, Deserialize)]
pub struct ProjectFile {
    pub name: String,
    pub source: String,
}

/// The result of formatting a source text.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FormatResult {
    /// The canonical text, or `None` when the text cannot be formatted.
    pub formatted: Option<String>,
    /// Why the text cannot be formatted: its lexical or syntax errors, or a comment the
    /// formatter has no place for.
    pub diagnostics: Vec<WasmDiagnostic>,
}

/// The result of checking a project.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectCheckResult {
    /// One entry per source file of the request, errors or not, so the caller can clear the
    /// errors of files that no longer have any.
    pub files: Vec<FileCheck>,
    /// Set when the request could not be read; `files` is empty then.
    pub error: Option<String>,
}

/// The diagnostics of one file of a project.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileCheck {
    pub file: String,
    pub diagnostics: Vec<WasmDiagnostic>,
}

/// The result of running a project.
#[derive(Debug, Serialize)]
#[serde(
    tag = "status",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum RunResult {
    /// `main` finished; `output` is everything it printed, and `exit_code` the last code it
    /// set with `process.setExitCode` (0 if none).
    Ok {
        output: Vec<OutputLine>,
        exit_code: u8,
    },
    /// The project does not compile.
    CompileError { diagnostics: Vec<FileDiagnostic> },
    /// The program aborted. `output` is what it printed before that.
    FatalError {
        output: Vec<OutputLine>,
        message: String,
        /// Whether the compiler is meant to prevent this error (a bug in inflexible if it
        /// happens).
        internal: bool,
        location: Option<WasmLocation>,
        /// The calls that led to the error, innermost first (decision 0030); empty when it
        /// happened in `main` itself.
        trace: Vec<WasmTraceLine>,
    },
}

/// A line the program printed, in the order printed: `error` when it went to standard error
/// (`console.printError`), which the playground shows in another style.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OutputLine {
    pub text: String,
    pub error: bool,
}

/// A line of a stack trace: `text`, then " at " and the location when there is one, then
/// `after` (", repeated 12 times", or empty).
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WasmTraceLine {
    pub text: String,
    pub location: Option<WasmLocation>,
    pub after: String,
}

/// A compile error and the file it belongs to.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileDiagnostic {
    pub file: String,
    #[serde(flatten)]
    pub diagnostic: WasmDiagnostic,
}

/// A range of a file, with 1-based lines and UTF-16 columns; the end is exclusive.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WasmLocation {
    pub file: String,
    pub start_line: usize,
    pub start_column: usize,
    pub end_line: usize,
    pub end_column: usize,
}

/// A 1-based line and a 1-based column counted in UTF-16 code units.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Position {
    line: usize,
    column: usize,
}

/// Lexes and parses `source`, returning every diagnostic in editor coordinates.
pub fn check(source: &str) -> CheckResult {
    let file = SourceFile::new(FILE_NAME, source);
    let (_, diagnostics) = parse_file(&file);
    CheckResult {
        diagnostics: diagnostics
            .iter()
            .map(|diagnostic| convert_diagnostic(source, diagnostic))
            .collect(),
    }
}

/// [`check`] serialized as JSON.
pub fn check_json(source: &str) -> String {
    serde_json::to_string(&check(source)).expect("check results always serialize")
}

/// Checks every `.ifx` file of the project made of `files`, with the modules they import, as
/// `inflexible check <folder>` does: syntax, import, name resolution and type errors, without
/// running anything. The other files are resources (`resources/config.yaml`, decision 0024):
/// they are read by `resource::load`, and the result has an entry for each of them too, with
/// the errors found inside them.
pub fn check_project(files: Vec<ProjectFile>) -> ProjectCheckResult {
    let names: Vec<String> = files.iter().map(|file| file.name.clone()).collect();
    let roots: Vec<String> = names
        .iter()
        .filter(|name| name.ends_with(&format!(".{FILE_EXTENSION}")))
        .cloned()
        .collect();
    let sources = MemorySources(
        files
            .into_iter()
            .map(|file| (file.name, file.source))
            .collect(),
    );
    let roots: Vec<&str> = roots.iter().map(String::as_str).collect();
    let mut errors = inflexible_types::check(&roots, &sources);
    let files = names
        .iter()
        .map(|name| {
            let diagnostics = match errors.iter().position(|e| e.source.name() == name) {
                Some(index) => {
                    let file = errors.swap_remove(index);
                    file.diagnostics
                        .iter()
                        .map(|diagnostic| convert_diagnostic(file.source.text(), diagnostic))
                        .collect()
                }
                None => Vec::new(),
            };
            FileCheck {
                file: name.clone(),
                diagnostics,
            }
        })
        .collect();
    ProjectCheckResult { files, error: None }
}

/// [`check_project`] with the files given as JSON (`[{"name": "main.ifx", "source": "..."}]`),
/// and the result serialized as JSON.
pub fn check_project_json(files_json: &str) -> String {
    let result = match serde_json::from_str::<Vec<ProjectFile>>(files_json) {
        Ok(files) => check_project(files),
        Err(error) => ProjectCheckResult {
            files: Vec::new(),
            error: Some(format!("invalid request from the playground: {error}")),
        },
    };
    serde_json::to_string(&result).expect("check results always serialize")
}

/// Source files kept in memory, by root-relative path.
struct MemorySources(BTreeMap<String, String>);

impl SourceProvider for MemorySources {
    fn read(&self, path: &str) -> Option<String> {
        self.0.get(path).cloned()
    }
}

/// The host of a playground run: a [`BufferedHost`] (no input, arguments or environment
/// variables, files in memory) whose clock and zone are the browser's (decision 0017), whose
/// random numbers come from a seed the browser sends with the run, and which cannot run other
/// programs (decision 0030) or send requests (decision 0031). What the program prints goes to
/// `lines`, standard output and standard error together, in order.
struct PlaygroundHost {
    buffer: BufferedHost,
    lines: Vec<OutputLine>,
}

impl PlaygroundHost {
    fn new(seed: u64) -> Self {
        Self {
            buffer: BufferedHost {
                random: Generator::from_seed(seed),
                ..BufferedHost::default()
            },
            lines: Vec::new(),
        }
    }
}

/// Why the playground cannot run another program.
fn no_processes_in_the_playground(command: &str) -> String {
    format!("cannot run {command}: the playground cannot run other programs")
}

/// Why the playground cannot send a request: a browser only lets a page reach the servers that
/// allow it (CORS), and follows redirects itself, so requests would not behave as in the CLI
/// (decision 0031).
fn no_network_in_the_playground(request: &HttpRequest) -> String {
    request.failure("the playground cannot use the network")
}

impl Host for PlaygroundHost {
    fn print(&mut self, text: &str) {
        self.lines.push(OutputLine {
            text: text.to_string(),
            error: false,
        });
    }

    fn print_error(&mut self, text: &str) {
        self.lines.push(OutputLine {
            text: text.to_string(),
            error: true,
        });
    }

    fn read_line(&mut self) -> Option<String> {
        self.buffer.read_line()
    }

    fn read_file(&mut self, path: &str) -> Result<String, String> {
        self.buffer.read_file(path)
    }

    fn write_file(&mut self, path: &str, content: &str) -> Result<(), String> {
        self.buffer.write_file(path, content)
    }

    fn args(&self) -> Vec<String> {
        self.buffer.args()
    }

    fn variable(&self, name: &str) -> Option<String> {
        self.buffer.variable(name)
    }

    fn now(&self) -> Timestamp {
        browser::now()
    }

    fn zone(&self) -> String {
        browser::zone()
    }

    fn random(&mut self) -> &mut Generator {
        self.buffer.random()
    }

    fn set_exit_code(&mut self, code: u8) {
        self.buffer.set_exit_code(code);
    }

    fn run_process(&mut self, command: &str, _args: &[String]) -> Result<ProcessOutput, String> {
        Err(no_processes_in_the_playground(command))
    }

    fn send_http(&mut self, request: &HttpRequest) -> Result<HttpResponse, String> {
        Err(no_network_in_the_playground(request))
    }
}

/// The browser's clock and time zone. Both are plain globals (`Date`, `Intl`), so they also
/// work in the Web Worker where the playground runs programs.
#[cfg(target_arch = "wasm32")]
mod browser {
    use inflexible_eval::{FIXED_ZONE, Timestamp};
    use wasm_bindgen::prelude::wasm_bindgen;

    #[wasm_bindgen]
    extern "C" {
        /// `Date.now()`: milliseconds since 1970-01-01T00:00:00Z.
        #[wasm_bindgen(js_namespace = Date, js_name = now)]
        fn date_now() -> f64;

        #[wasm_bindgen(js_namespace = Intl)]
        type DateTimeFormat;

        #[wasm_bindgen(constructor, js_namespace = Intl)]
        fn new() -> DateTimeFormat;

        #[wasm_bindgen(method, js_name = resolvedOptions)]
        fn resolved_options(this: &DateTimeFormat) -> ResolvedOptions;

        type ResolvedOptions;

        /// The IANA name of the browser's zone, such as `America/Sao_Paulo`.
        #[wasm_bindgen(method, getter, js_name = timeZone)]
        fn time_zone(this: &ResolvedOptions) -> Option<String>;
    }

    /// The current instant, with the millisecond precision of `Date.now()`.
    pub fn now() -> Timestamp {
        Timestamp::from_millisecond(date_now() as i64).unwrap_or(Timestamp::UNIX_EPOCH)
    }

    pub fn zone() -> String {
        DateTimeFormat::new()
            .resolved_options()
            .time_zone()
            .unwrap_or_else(|| FIXED_ZONE.to_string())
    }
}

/// Native builds of this crate only run its unit tests: they read the system's clock, cut to
/// milliseconds like the browser's, and the system's zone.
#[cfg(not(target_arch = "wasm32"))]
mod browser {
    use inflexible_eval::{Host, SystemHost, Timestamp};

    pub fn now() -> Timestamp {
        let now = SystemHost::default().now();
        Timestamp::from_millisecond(now.as_millisecond()).unwrap_or(now)
    }

    pub fn zone() -> String {
        SystemHost::default().zone()
    }
}

/// Loads the project made of `files` and runs `main` of `entry` (a root-relative path such as
/// `main.ifx`). The program has no input, no files, no arguments and no environment variables;
/// the clock is the browser's, and `seed` starts its random numbers (the browser draws one for
/// each run). The limits are the defaults, the same as in the CLI: the interpreter keeps its
/// frames on the heap, so deep recursion does not depend on the browser's small stack
/// (decision 0019).
pub fn run(files: Vec<ProjectFile>, entry: &str, seed: u64) -> RunResult {
    let sources = MemorySources(
        files
            .into_iter()
            .map(|file| (file.name, file.source))
            .collect(),
    );
    let program = match inflexible_eval::load(entry, &sources) {
        Ok(program) => program,
        Err(errors) => return compile_error(entry, &errors),
    };
    if let Err(errors) = inflexible_eval::require_main(&program) {
        return compile_error(entry, &errors);
    }
    let mut host = PlaygroundHost::new(seed);
    let options = RunOptions::default();
    match inflexible_eval::run_main(&program, &mut host, &options) {
        Ok(()) => RunResult::Ok {
            output: host.lines,
            exit_code: host.buffer.exit_code,
        },
        Err(fatal) => fatal_error(&program, host.lines, fatal),
    }
}

/// [`run`] with the files given as JSON (`[{"name": "main.ifx", "source": "..."}]`), and the
/// result serialized as JSON.
pub fn run_json(files_json: &str, entry: &str, seed: u64) -> String {
    let result = match serde_json::from_str::<Vec<ProjectFile>>(files_json) {
        Ok(files) => run(files, entry, seed),
        Err(error) => RunResult::FatalError {
            output: Vec::new(),
            message: invalid_request(&error),
            internal: false,
            location: None,
            trace: Vec::new(),
        },
    };
    serde_json::to_string(&result).expect("run results always serialize")
}

fn invalid_request(error: &serde_json::Error) -> String {
    format!("invalid request from the playground: {error}")
}

/// A fatal error as one line of text, with the line where it happened when it is known.
fn fatal_text(program: &Program, fatal: &Fatal) -> String {
    let at = fatal.location.as_ref().and_then(|(module, span)| {
        let source = program.source(module)?;
        Some(format!(
            " (line {} of {})",
            position(source.text(), span.start).line,
            source.name()
        ))
    });
    // The location goes after the first line of the message: a fake's message lists what was
    // configured on the lines below (decision 0032).
    let (first, rest) = match fatal.message.split_once('\n') {
        Some((first, rest)) => (first, format!("\n{rest}")),
        None => (fatal.message.as_str(), String::new()),
    };
    format!("fatal error: {first}{}{rest}", at.unwrap_or_default())
}

fn compile_error(entry: &str, errors: &[FileErrors]) -> RunResult {
    RunResult::CompileError {
        diagnostics: compile_diagnostics(entry, errors),
    }
}

/// The compile errors of a project, with the file of each; never empty.
fn compile_diagnostics(entry: &str, errors: &[FileErrors]) -> Vec<FileDiagnostic> {
    let mut diagnostics: Vec<FileDiagnostic> = errors
        .iter()
        .flat_map(|file| {
            file.diagnostics.iter().map(|diagnostic| FileDiagnostic {
                file: file.source.name().to_string(),
                diagnostic: convert_diagnostic(file.source.text(), diagnostic),
            })
        })
        .collect();
    if diagnostics.is_empty() {
        // Not expected from the loader, but a compile failure must never look like success.
        let at = WasmLabel {
            message: String::new(),
            start_line: 1,
            start_column: 1,
            end_line: 1,
            end_column: 1,
        };
        diagnostics.push(FileDiagnostic {
            file: entry.to_string(),
            diagnostic: WasmDiagnostic {
                message: format!("could not load {entry}"),
                help: None,
                primary: at,
                secondary: Vec::new(),
            },
        });
    }
    diagnostics
}

fn fatal_error(program: &Program, output: Vec<OutputLine>, fatal: Fatal) -> RunResult {
    let location = fatal
        .location
        .as_ref()
        .and_then(|(module, span)| wasm_location(program, module, *span));
    let trace = fatal
        .trace_lines(program)
        .into_iter()
        .map(|line| {
            let after = line.describe(None)[line.text.len()..].to_string();
            WasmTraceLine {
                location: line
                    .location
                    .as_ref()
                    .and_then(|(module, span)| wasm_location(program, module, *span)),
                text: line.text,
                after,
            }
        })
        .collect();
    RunResult::FatalError {
        output,
        message: fatal.message,
        internal: fatal.internal,
        location,
        trace,
    }
}

/// `span` of the module `module` in editor coordinates.
fn wasm_location(program: &Program, module: &str, span: Span) -> Option<WasmLocation> {
    let source = program.source(module)?;
    let start = position(source.text(), span.start);
    let end = position(source.text(), span.end);
    Some(WasmLocation {
        file: source.name().to_string(),
        start_line: start.line,
        start_column: start.column,
        end_line: end.line,
        end_column: end.column,
    })
}

/// The canonical text of `source` (SPEC 8), or the errors that prevent formatting it.
pub fn format(source: &str) -> FormatResult {
    let file = SourceFile::new(FILE_NAME, source);
    match inflexible_syntax::format(&file) {
        Ok(formatted) => FormatResult {
            formatted: Some(formatted),
            diagnostics: Vec::new(),
        },
        Err(diagnostics) => FormatResult {
            formatted: None,
            diagnostics: diagnostics
                .iter()
                .map(|diagnostic| convert_diagnostic(source, diagnostic))
                .collect(),
        },
    }
}

/// [`format`] serialized as JSON.
pub fn format_json(source: &str) -> String {
    serde_json::to_string(&format(source)).expect("format results always serialize")
}

/// The syntax tree of `source` as indented text, produced even when there are errors.
pub fn dump_ast(source: &str) -> String {
    let file = SourceFile::new(FILE_NAME, source);
    let (module, _) = parse_file(&file);
    ast::dump(&module, &file)
}

/// The version of this crate.
pub fn version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

fn convert_diagnostic(text: &str, diagnostic: &Diagnostic) -> WasmDiagnostic {
    WasmDiagnostic {
        message: diagnostic.message.clone(),
        help: diagnostic.help.clone(),
        primary: convert_label(text, &diagnostic.primary),
        secondary: diagnostic
            .secondary
            .iter()
            .map(|label| convert_label(text, label))
            .collect(),
    }
}

fn convert_label(text: &str, label: &Label) -> WasmLabel {
    let Span { start, end } = label.span;
    let start = position(text, start);
    let end = position(text, end);
    WasmLabel {
        message: label.message.clone(),
        start_line: start.line,
        start_column: start.column,
        end_line: end.line,
        end_column: end.column,
    }
}

/// Converts a byte offset into a line and a UTF-16 column.
///
/// Offsets past the end are clamped to the end, and offsets inside a multi-byte character are
/// moved back to its first byte.
fn position(text: &str, offset: u32) -> Position {
    let mut offset = (offset as usize).min(text.len());
    while !text.is_char_boundary(offset) {
        offset -= 1;
    }
    let prefix = &text[..offset];
    let line_start = prefix.rfind('\n').map_or(0, |index| index + 1);
    Position {
        line: prefix.matches('\n').count() + 1,
        column: prefix[line_start..].encode_utf16().count() + 1,
    }
}

// ----- JavaScript exports ----------------------------------------------------------------

/// Lexes and parses `source` and returns a JSON-encoded `CheckResult`:
///
/// ```ts
/// interface CheckResult { diagnostics: WasmDiagnostic[] }
/// interface WasmDiagnostic { message: string; help: string | null; primary: WasmLabel; secondary: WasmLabel[] }
/// interface WasmLabel { message: string; startLine: number; startColumn: number; endLine: number; endColumn: number }
/// ```
///
/// Lines and columns are 1-based, columns count UTF-16 code units and the end is exclusive.
/// Empty spans are reported as-is (`endColumn == startColumn`).
#[wasm_bindgen(js_name = check)]
pub fn check_export(source: &str) -> String {
    check_json(source)
}

/// Checks every `.ifx` file of the project made of `filesJson` (`[{"name": "main.ifx",
/// "source": "..."}]`, names relative to the project root): syntax, imports, name resolution,
/// types, the "one way" rules and the canonical format, without running anything. Returns a JSON-encoded `ProjectCheckResult`, with one
/// entry per `.ifx` file, in the order given:
///
/// ```ts
/// interface ProjectCheckResult {
///   files: { file: string; diagnostics: WasmDiagnostic[] }[];
///   error: string | null;
/// }
/// ```
///
/// Positions follow the same rules as `check`.
#[wasm_bindgen(js_name = checkProject)]
pub fn check_project_export(files_json: &str) -> String {
    check_project_json(files_json)
}

/// Loads the project made of `filesJson` (`[{"name": "main.ifx", "source": "..."}]`, names
/// relative to the project root) and runs `main` of `entry`; `seed` (a whole number from 0 to
/// 2^53 - 1, drawn by the browser) starts the program's random numbers. Returns a JSON-encoded
/// `RunResult`:
///
/// ```ts
/// type RunResult =
///   | { status: "ok"; output: OutputLine[]; exitCode: number }
///   | { status: "compileError"; diagnostics: (WasmDiagnostic & { file: string })[] }
///   | { status: "fatalError"; output: OutputLine[]; message: string; internal: boolean;
///       location: WasmLocation | null; trace: TraceLine[] };
/// interface OutputLine { text: string; error: boolean }
/// interface WasmLocation { file: string; startLine: number; startColumn: number;
///                          endLine: number; endColumn: number }
/// interface TraceLine { text: string; location: WasmLocation | null; after: string }
/// ```
#[wasm_bindgen(js_name = run)]
pub fn run_export(files_json: &str, entry: &str, seed: f64) -> String {
    // A float that is not a whole number in range cannot come from the playground; `as`
    // saturates it (and reads NaN as 0), so any value still gives a seed.
    run_json(files_json, entry, seed as u64)
}

/// Loads the project made of `filesJson` and runs every test of the test file `entry` (SPEC
/// 12.2), as `inflexible test` does, with a step limit for each test (decision 0025). Returns a
/// JSON-encoded `TestReport`:
///
/// ```ts
/// type TestReport =
///   | { status: "ok"; cases: TestCase[] }
///   | { status: "compileError"; diagnostics: (WasmDiagnostic & { file: string })[] }
///   | { status: "invalid"; message: string };
/// interface TestCase {
///   name: string;              // the test function, in the order of the file
///   hidden: boolean;           // the name starts with `hidden`
///   call: string | null;       // the comment above the test
///   passed: boolean;
///   expected: string | null;   // set when `test::equal` failed
///   actual: string | null;
///   message: string | null;    // any other failure
/// }
/// ```
#[wasm_bindgen(js_name = runTests)]
pub fn run_tests_export(files_json: &str, entry: &str) -> String {
    test_run::run_tests_json(files_json, entry)
}

/// Runs the tests of every file under `tests/` of a project, as `inflexible test` does (SPEC
/// 12.2): the examples use it. `filesJson` is as for `runTests`. The report has the same shape,
/// with the cases of all the test files in the order of their paths and no case marked hidden.
#[wasm_bindgen(js_name = runProjectTests)]
pub fn run_project_tests_export(files_json: &str) -> String {
    test_run::run_project_tests_json(files_json)
}

/// Formats `source` in canonical form (SPEC 8). Returns a JSON-encoded `FormatResult`:
///
/// ```ts
/// interface FormatResult { formatted: string | null; diagnostics: WasmDiagnostic[] }
/// ```
///
/// `formatted` is `null` when the text has syntax errors (listed in `diagnostics`): the
/// formatter never guesses what a broken program means.
#[wasm_bindgen(js_name = format)]
pub fn format_export(source: &str) -> String {
    format_json(source)
}

/// The syntax tree of `source` as indented text, produced even when there are errors.
#[wasm_bindgen(js_name = dumpAst)]
pub fn dump_ast_export(source: &str) -> String {
    dump_ast(source)
}

/// The version of the inflexible front end, such as `"0.1.0"`.
#[wasm_bindgen(js_name = version)]
pub fn version_export() -> String {
    version()
}

#[cfg(test)]
mod tests;
