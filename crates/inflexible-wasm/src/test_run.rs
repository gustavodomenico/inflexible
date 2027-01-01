//! Running the tests of a project and reporting them case by case (decision 0025).
//!
//! The report has one [`TestCase`] per public function of the test file, in the order they are
//! written in the file. Two conventions of the exercise test files give the cases more to show:
//!
//! - a function whose name starts with `hidden` is a hidden case: the playground shows it only
//!   as a count, unless it fails;
//! - the documentation comment above a test (the `//` lines right above `pub fn`) says what the
//!   case calls, such as `// double(21)`. It is the input shown when a hidden case fails.

use inflexible_eval::{BufferedHost, Fatal, Program, RunOptions, Value};
use serde::Serialize;

use crate::{
    FileDiagnostic, MemorySources, ProjectFile, compile_diagnostics, fatal_text, invalid_request,
};

/// Machine steps one test may use before it is stopped (the "step limit" of the exercises). A
/// correct solution of any exercise uses a few thousand; this is far above that and still ends
/// an endless loop in well under a second.
pub const STEP_LIMIT: u64 = 5_000_000;

/// The prefix of the name of a hidden case.
const HIDDEN_PREFIX: &str = "hidden";

/// The result of running the tests of a project.
#[derive(Debug, Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum TestReport {
    /// Every test ran, and passed or failed.
    Ok { cases: Vec<TestCase> },
    /// The project does not compile.
    CompileError { diagnostics: Vec<FileDiagnostic> },
    /// The request itself was invalid.
    Invalid { message: String },
}

/// The outcome of one test.
#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TestCase {
    /// The name of the test function (`doubleOfThree`).
    pub name: String,
    /// Whether the name starts with `hidden`.
    pub hidden: bool,
    /// The comment above the test: what it calls.
    pub call: Option<String>,
    pub passed: bool,
    /// For a failure of `test::equal`: the value that was expected and the one found, as the
    /// language writes them.
    pub expected: Option<String>,
    pub actual: Option<String>,
    /// For any other failure: the message of the test or the fatal error.
    pub message: Option<String>,
}

impl TestCase {
    fn new(name: &str, call: Option<String>) -> Self {
        Self {
            name: name.to_string(),
            hidden: name.starts_with(HIDDEN_PREFIX),
            call,
            passed: false,
            expected: None,
            actual: None,
            message: None,
        }
    }
}

/// Loads `entry` (a test file such as `tests/doublingTest.ifx`) with the other files and runs
/// each of its tests, with the clock and zone of `inflexible test` (decision 0017). A test that
/// is not done after [`STEP_LIMIT`] steps fails, and the tests after it are not run.
pub fn run_tests(files: Vec<ProjectFile>, entry: &str) -> TestReport {
    run_tests_with_limit(files, entry, STEP_LIMIT)
}

/// [`run_tests`] with another step limit.
fn run_tests_with_limit(files: Vec<ProjectFile>, entry: &str, step_limit: u64) -> TestReport {
    let sources = MemorySources(
        files
            .into_iter()
            .map(|file| (file.name, file.source))
            .collect(),
    );
    let program = match inflexible_eval::load(entry, &sources) {
        Ok(program) => program,
        Err(errors) => {
            return TestReport::CompileError {
                diagnostics: compile_diagnostics(entry, &errors),
            };
        }
    };
    let text = sources.0.get(entry).map(String::as_str).unwrap_or_default();
    let module = inflexible_eval::entry_module(&program);
    let public = inflexible_eval::public_functions(&program, &module);
    let options = RunOptions {
        max_steps: Some(step_limit),
        ..RunOptions::default()
    };
    let mut cases = Vec::new();
    let mut stopped = false;
    for (name, call) in declared_tests(text, &public) {
        let mut case = TestCase::new(&name, call);
        if stopped {
            case.message = Some("not run: an earlier test ran too long".to_string());
            cases.push(case);
            continue;
        }
        let mut host = BufferedHost::default();
        // A test takes the capabilities it asks for, as `main` does (SPEC 12.2).
        let capabilities = inflexible_eval::capabilities(&program, &module, &name);
        let result = inflexible_eval::call_function(
            &program,
            &module,
            &name,
            capabilities,
            &mut host,
            &options,
        );
        stopped = judge(&mut case, &program, result);
        cases.push(case);
    }
    TestReport::Ok { cases }
}

/// [`run_tests`] with the files given as JSON, and the report serialized as JSON.
pub fn run_tests_json(files_json: &str, entry: &str) -> String {
    let report = match serde_json::from_str::<Vec<ProjectFile>>(files_json) {
        Ok(files) => run_tests(files, entry),
        Err(error) => TestReport::Invalid {
            message: invalid_request(&error),
        },
    };
    serde_json::to_string(&report).expect("test reports always serialize")
}

/// Fills in `case` from what its test returned. Returns whether the test was stopped by the
/// step limit.
fn judge(case: &mut TestCase, program: &Program, result: Result<Value, Fatal>) -> bool {
    let value = match result {
        Ok(value) => value,
        Err(fatal) => {
            let limit = fatal.message.starts_with("the program ran too long");
            case.message = Some(fatal_text(program, &fatal));
            return limit;
        }
    };
    match value.as_result() {
        Ok(Ok(Value::Data(data))) if &*data.type_name == "Unit" => case.passed = true,
        Ok(Err(Value::String(message))) => match split_expectation(message) {
            Some((expected, actual)) => {
                case.expected = Some(expected);
                case.actual = Some(actual);
            }
            None => case.message = Some(message.to_string()),
        },
        Ok(Err(error)) => case.message = Some(error.show()),
        _ => {
            case.message = Some(format!(
                "a test must return Result(Unit, String), but it returned {}",
                value.show()
            ));
        }
    }
    false
}

/// The tests of a test file in the order they are written, each with its comment. `public` has
/// the names the loader found; a name the scan does not see (it should not happen) goes last.
fn declared_tests(text: &str, public: &[String]) -> Vec<(String, Option<String>)> {
    let mut found: Vec<(String, Option<String>)> = Vec::new();
    let mut comment: Vec<&str> = Vec::new();
    for line in text.lines() {
        if let Some(rest) = line.trim_start().strip_prefix("//") {
            comment.push(rest.trim());
            continue;
        }
        if let Some(rest) = line.strip_prefix("pub fn ") {
            let name: String = rest
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric())
                .collect();
            if public.contains(&name) {
                let call = (!comment.is_empty()).then(|| comment.join(" "));
                found.push((name, call));
            }
        }
        comment.clear();
    }
    for name in public {
        if !found.iter().any(|(known, _)| known == name) {
            found.push((name.clone(), None));
        }
    }
    found
}

/// Splits the message of `test::equal`, `expected <value>, found <value>`, into the two
/// values. The first `, found ` outside a string literal is the separator.
fn split_expectation(message: &str) -> Option<(String, String)> {
    const SEPARATOR: &str = ", found ";
    let rest = message.strip_prefix("expected ")?;
    let mut in_string = false;
    let mut escaped = false;
    for (index, c) in rest.char_indices() {
        if in_string {
            match (escaped, c) {
                (true, _) => escaped = false,
                (false, '\\') => escaped = true,
                (false, '"') => in_string = false,
                _ => {}
            }
        } else if c == '"' {
            in_string = true;
        } else if rest[index..].starts_with(SEPARATOR) {
            let expected = &rest[..index];
            let actual = &rest[index + SEPARATOR.len()..];
            return Some((expected.to_string(), actual.to_string()));
        }
    }
    None
}

#[cfg(test)]
mod tests;
