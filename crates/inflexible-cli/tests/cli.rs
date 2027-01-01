//! End-to-end tests running the `inflexible` binary.

use std::process::{Command, Output};

fn inflexible(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_inflexible"))
        .args(args)
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("inflexible binary runs")
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
fn version_prints_the_workspace_version() {
    let expected = format!("inflexible {}\n", env!("CARGO_PKG_VERSION"));
    for flag in ["--version", "-V"] {
        let output = inflexible(&[flag]);
        assert_eq!(exit_code(&output), Some(0), "{flag}");
        assert_eq!(stdout(&output), expected, "{flag}");
    }
}

#[test]
fn help_prints_the_usage_on_stdout() {
    for flag in ["--help", "-h"] {
        let output = inflexible(&[flag]);
        assert_eq!(exit_code(&output), Some(0), "{flag}");
        assert_eq!(stderr(&output), "", "{flag}");
        let text = stdout(&output);
        assert!(
            text.starts_with(&format!("inflexible {}", env!("CARGO_PKG_VERSION"))),
            "{flag}"
        );
        for expected in [
            "--version (or -V)",
            "--help (or -h)",
            "inflexible run <file.ifx>",
            "inflexible test",
            "inflexible check",
            "inflexible fmt",
            "inflexible debug tokens",
            "inflexible debug ast",
            "exit codes: 0 success, 1 compile errors",
            "2 fatal runtime error",
            "101 a bug of inflexible",
        ] {
            assert!(text.contains(expected), "{flag}: {expected}\n{text}");
        }
    }
}

#[test]
fn check_accepts_an_example_project() {
    // Each example folder is a project of its own (decision 0016); `examples/` as a whole is
    // not one, so the examples are checked one by one (see `check_accepts_every_example`).
    let output = inflexible(&["check", "../../examples/types/records"]);
    assert!(output.status.success(), "stderr:\n{}", stderr(&output));
    assert_eq!(stdout(&output), "checked 3 files: no errors\n");
}

#[test]
fn check_accepts_every_example() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let mut checked = 0;
    for category in std::fs::read_dir(&root).expect("examples folder") {
        let category = category.expect("entry").path();
        if !category.is_dir() {
            continue;
        }
        for example in std::fs::read_dir(&category).expect("category folder") {
            let example = example.expect("entry").path();
            if !example.is_dir() {
                continue;
            }
            let output = inflexible(&["check", &example.to_string_lossy()]);
            assert!(
                output.status.success(),
                "{}:\n{}",
                example.display(),
                stderr(&output)
            );
            checked += 1;
        }
    }
    assert!(checked >= 19, "only {checked} examples checked");
}

#[test]
fn check_reports_errors_with_source_and_help() {
    let output = inflexible(&[
        "check",
        "../inflexible-syntax/tests/fixtures/lex/integers.ifx",
    ]);
    assert!(!output.status.success());
    let errors = stderr(&output);
    assert!(errors.contains("error: numbers with 5 or more digits need a `_` separator"));
    assert!(errors.contains("pub let missingSeparator: Int = 10000"));
    assert!(errors.contains("help: write `10_000`"));
    assert!(errors.contains("found 4 errors in 1 file"));
}

#[test]
fn check_reports_resolution_errors_across_files() {
    let output = inflexible(&["check", "tests/fixtures/check/broken"]);
    assert_eq!(exit_code(&output), Some(1), "stderr:\n{}", stderr(&output));
    assert_eq!(stdout(&output), "");
    let errors = stderr(&output);
    assert!(
        errors.contains("error: `user::contact` is a method: call it on its first argument"),
        "{errors}"
    );
    assert!(errors.contains("help: write `u.contact()`"), "{errors}");
    assert!(
        errors.contains("tests/fixtures/check/broken/main.ifx:5:17"),
        "{errors}"
    );
    assert!(
        errors.contains("error: unknown name `greeting`"),
        "{errors}"
    );
    assert!(
        errors.contains("tests/fixtures/check/broken/main.ifx:6:17"),
        "{errors}"
    );
    // `report.ifx` is not imported by any other file: a check covers it anyway.
    assert!(
        errors.contains("error: module `numbers` is not imported"),
        "{errors}"
    );
    assert!(
        errors.contains("tests/fixtures/check/broken/report.ifx:3:3"),
        "{errors}"
    );
    assert!(errors.contains("found 3 errors in 2 files"), "{errors}");
}

#[test]
fn check_accepts_a_project_with_tests() {
    let output = inflexible(&["check", "tests/fixtures/check/clean"]);
    assert!(output.status.success(), "stderr:\n{}", stderr(&output));
    assert_eq!(stdout(&output), "checked 3 files: no errors\n");
}

#[test]
fn check_of_a_file_covers_the_file_and_its_imports() {
    let output = inflexible(&["check", "tests/fixtures/check/broken/main.ifx"]);
    assert_eq!(exit_code(&output), Some(1), "stderr:\n{}", stderr(&output));
    let errors = stderr(&output);
    assert!(errors.contains("unknown name `greeting`"), "{errors}");
    assert!(!errors.contains("report.ifx"), "{errors}");
    assert!(errors.contains("found 2 errors in 1 file"), "{errors}");

    let output = inflexible(&["check", "tests/fixtures/check/broken/tests/userTest.ifx"]);
    assert!(output.status.success(), "stderr:\n{}", stderr(&output));
    assert_eq!(stdout(&output), "checked 1 file: no errors\n");
}

#[test]
fn check_takes_one_path() {
    let output = inflexible(&[
        "check",
        "tests/fixtures/check/clean",
        "../../examples/types/records",
    ]);
    assert_eq!(exit_code(&output), Some(1));
    assert!(stderr(&output).contains("invalid arguments"));
}

#[test]
fn check_rejects_missing_paths() {
    let output = inflexible(&["check", "nope.ifx"]);
    assert!(!output.status.success());
    assert!(stderr(&output).contains("nope.ifx does not exist"));
    // A folder exists: saying it does not would be wrong.
    let output = inflexible(&["run", "tests/fixtures/run"]);
    assert_eq!(exit_code(&output), Some(1));
    assert!(
        stderr(&output).contains("tests/fixtures/run is a folder"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn debug_tokens_prints_one_token_per_line() {
    let output = inflexible(&[
        "debug",
        "tokens",
        "../../examples/repetition/fibonacci/main.ifx",
    ]);
    assert!(output.status.success(), "stderr:\n{}", stderr(&output));
    let tokens = stdout(&output);
    assert!(tokens.starts_with("   1:1    Pub\n"));
    assert!(tokens.contains("LowerIdent(\"fibStep\")"));
    assert!(tokens.trim_end().ends_with("Eof"));
}

#[test]
fn check_reports_syntax_errors() {
    let output = inflexible(&[
        "check",
        "../inflexible-syntax/tests/fixtures/parse/operators.ifx",
    ]);
    assert!(!output.status.success());
    let errors = stderr(&output);
    assert!(errors.contains("error: comparisons cannot be chained"));
    assert!(errors.contains("help: compare twice and join with `and`"));
    assert!(errors.contains("found 3 errors in 1 file"));
}

#[test]
fn debug_ast_prints_the_tree() {
    let output = inflexible(&[
        "debug",
        "ast",
        "../../examples/repetition/fibonacci/main.ifx",
    ]);
    assert!(output.status.success(), "stderr:\n{}", stderr(&output));
    let tree = stdout(&output);
    assert!(tree.starts_with("pub fn main(console: Console) -> Unit @1:1-3:2\n"));
    assert!(tree.contains("  doc \"Computes the n-th Fibonacci number.\""));
    assert!(tree.contains("arm _ -> @13:5-13:34"));
}

fn exit_code(output: &Output) -> Option<i32> {
    output.status.code()
}

#[test]
fn run_prints_the_output_of_main() {
    let output = inflexible(&["run", "../../examples/repetition/fibonacci/main.ifx"]);
    assert!(output.status.success(), "stderr:\n{}", stderr(&output));
    assert_eq!(stdout(&output), "55\n");
}

#[test]
fn run_loads_the_imported_modules() {
    let output = inflexible(&["run", "../../examples/types/records/main.ifx"]);
    assert!(output.status.success(), "stderr:\n{}", stderr(&output));
    let text = stdout(&output);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 4, "stdout:\n{text}");
    assert_eq!(lines[0], "ana@email.com");
    assert_eq!(lines[1], "Bia has no email");
    assert!(
        lines[2].starts_with("error: invalid age: "),
        "stdout:\n{text}"
    );
    assert_eq!(lines[3], "error: empty name");
}

#[test]
fn run_passes_the_arguments_to_the_program() {
    let output = inflexible(&["run", "tests/fixtures/run/arguments.ifx", "one", "two"]);
    assert!(output.status.success(), "stderr:\n{}", stderr(&output));
    assert_eq!(stdout(&output), "one\ntwo\n");
}

#[test]
fn run_reports_fatal_errors_with_exit_code_2() {
    let output = inflexible(&["run", "tests/fixtures/run/divisionByZero.ifx"]);
    assert_eq!(exit_code(&output), Some(2), "stderr:\n{}", stderr(&output));
    assert_eq!(stdout(&output), "before\n");
    let errors = stderr(&output);
    assert!(
        errors.contains("error: fatal error: division by zero"),
        "{errors}"
    );
    assert!(
        errors.contains("tests/fixtures/run/divisionByZero.ifx:7:3"),
        "{errors}"
    );
    assert!(errors.contains("a / b"), "{errors}");
}

// ----- command line essentials (decision 0030) ---------------------------------------------

#[test]
fn run_exits_with_the_code_the_program_set() {
    let output = inflexible(&["run", "tests/fixtures/run/exitCode.ifx"]);
    assert_eq!(exit_code(&output), Some(3), "stderr:\n{}", stderr(&output));
    // Each stream gets only its own lines.
    assert_eq!(stdout(&output), "to standard output\n");
    assert_eq!(stderr(&output), "to standard error\n");
}

#[test]
fn run_refuses_an_exit_code_outside_a_byte() {
    let output = inflexible(&["run", "tests/fixtures/run/exitCodeOutOfRange.ifx"]);
    assert_eq!(exit_code(&output), Some(2), "stderr:\n{}", stderr(&output));
    let errors = stderr(&output);
    assert!(
        errors.contains("error: fatal error: exit code must be between 0 and 255, found 256"),
        "{errors}"
    );
}

#[test]
fn a_fatal_error_exits_with_2_whatever_code_was_set() {
    let output = inflexible(&["run", "tests/fixtures/run/exitCodeThenFatal.ifx"]);
    assert_eq!(exit_code(&output), Some(2), "stderr:\n{}", stderr(&output));
    assert!(stderr(&output).contains("division by zero"));
}

#[test]
fn run_shows_the_stack_trace_of_a_fatal_error() {
    let output = inflexible(&["run", "tests/fixtures/run/stackTrace.ifx"]);
    assert_eq!(exit_code(&output), Some(2), "stderr:\n{}", stderr(&output));
    assert_eq!(stdout(&output), "average: 15\n");
    let errors = stderr(&output);
    let file = "tests/fixtures/run/stackTrace.ifx";
    let expected = format!(
        "   = in `average` at {file}:14:3\n\
         \x20    called from `report` at {file}:8:14\n\
         \x20    called from a lambda in `main` at {file}:4:41\n\
         \x20    called from `main` at {file}:4:3\n"
    );
    assert!(errors.contains(&expected), "{errors}");
}

#[test]
fn run_collapses_recursion_in_the_stack_trace() {
    let output = inflexible(&["run", "tests/fixtures/run/deepRecursion.ifx"]);
    assert_eq!(exit_code(&output), Some(2), "stderr:\n{}", stderr(&output));
    let errors = stderr(&output);
    let file = "tests/fixtures/run/deepRecursion.ifx";
    assert!(
        errors.contains(&format!(
            "called from `sum` at {file}:10:14, repeated 1,999,998 times\n"
        )),
        "{errors}"
    );
    assert!(
        errors.contains(&format!("called from `main` at {file}:4:17\n")),
        "{errors}"
    );
    // The trace stays short, however deep the recursion was.
    assert!(errors.lines().count() < 20, "{errors}");
}

#[test]
fn run_draws_random_numbers_from_the_operating_system() {
    let rolls = |output: &Output| -> Vec<u32> {
        stdout(output)
            .lines()
            .take(20)
            .map(|line| line.parse().expect("a number"))
            .collect()
    };
    let first = inflexible(&["run", "tests/fixtures/run/randomNumbers.ifx"]);
    assert!(first.status.success(), "stderr:\n{}", stderr(&first));
    assert!(
        stdout(&first).ends_with("float in range\n"),
        "{}",
        stdout(&first)
    );
    let first = rolls(&first);
    assert_eq!(first.len(), 20);
    assert!(first.iter().all(|roll| (1..=6).contains(roll)), "{first:?}");
    // Another run has another seed (twenty equal rolls would happen once in 6^20 runs).
    let second = rolls(&inflexible(&[
        "run",
        "tests/fixtures/run/randomNumbers.ifx",
    ]));
    assert_ne!(first, second);
}

#[cfg(unix)]
#[test]
fn run_runs_other_programs_without_a_shell() {
    let output = inflexible(&["run", "tests/fixtures/run/runProcess.ifx"]);
    assert!(output.status.success(), "stderr:\n{}", stderr(&output));
    assert_eq!(stdout(&output), "code 0: a  b $HOME\n");
    let output = inflexible(&[
        "run",
        "tests/fixtures/run/runProcess.ifx",
        "inflexible-no-such-program",
    ]);
    assert!(output.status.success(), "stderr:\n{}", stderr(&output));
    assert_eq!(stdout(&output), "");
    assert!(
        stderr(&output).starts_with("cannot run inflexible-no-such-program: "),
        "{}",
        stderr(&output)
    );
}

#[test]
fn run_reports_compile_errors_with_exit_code_1() {
    let output = inflexible(&["run", "tests/fixtures/run/unknownName.ifx"]);
    assert_eq!(exit_code(&output), Some(1), "stderr:\n{}", stderr(&output));
    assert_eq!(stdout(&output), "");
    let errors = stderr(&output);
    assert!(errors.contains("greeting"), "{errors}");
    assert!(
        errors.contains("tests/fixtures/run/unknownName.ifx:2:17"),
        "{errors}"
    );
    assert!(errors.contains("found 1 error in 1 file"), "{errors}");
}

#[test]
fn run_of_a_file_without_main_is_a_compile_error() {
    let output = inflexible(&["run", "tests/fixtures/run/noMain.ifx"]);
    assert_eq!(exit_code(&output), Some(1), "stderr:\n{}", stderr(&output));
    assert_eq!(stdout(&output), "");
    let errors = stderr(&output);
    assert!(
        errors.contains("error: `noMain.ifx` has no `pub fn main`"),
        "{errors}"
    );
    assert!(
        errors.contains("tests/fixtures/run/noMain.ifx:1:1"),
        "{errors}"
    );
    assert!(
        errors.contains("taking the capabilities the program uses"),
        "{errors}"
    );
    assert!(errors.contains("found 1 error in 1 file"), "{errors}");
    // A library module is still valid for `check`.
    let output = inflexible(&["check", "tests/fixtures/run/noMain.ifx"]);
    assert!(output.status.success(), "stderr:\n{}", stderr(&output));
}

#[test]
fn run_reports_out_of_memory_before_allocating() {
    for fixture in ["paddingOutOfMemory", "rangeOutOfMemory"] {
        let output = inflexible(&["run", &format!("tests/fixtures/run/{fixture}.ifx")]);
        assert_eq!(
            exit_code(&output),
            Some(2),
            "{fixture}: {}",
            stderr(&output)
        );
        let errors = stderr(&output);
        assert!(
            errors.contains("error: fatal error: out of memory"),
            "{fixture}: {errors}"
        );
        assert!(
            errors.contains(&format!("tests/fixtures/run/{fixture}.ifx:2:17")),
            "{fixture}: {errors}"
        );
    }
}

#[test]
fn run_stops_deep_recursion_with_a_stack_overflow() {
    let output = inflexible(&["run", "tests/fixtures/run/deepRecursion.ifx"]);
    assert_eq!(exit_code(&output), Some(2), "stderr:\n{}", stderr(&output));
    let errors = stderr(&output);
    assert!(
        errors.contains("error: fatal error: stack overflow"),
        "stderr:\n{errors}"
    );
    assert!(
        errors.contains("tests/fixtures/run/deepRecursion.ifx:10:14"),
        "stderr:\n{errors}"
    );
}

#[test]
fn run_allows_a_million_nested_calls() {
    let output = inflexible(&["run", "tests/fixtures/run/deepNonTailRecursion.ifx"]);
    assert!(output.status.success(), "stderr:\n{}", stderr(&output));
    assert_eq!(stdout(&output), "500000500000\n500000\n");
}

#[test]
fn run_does_not_limit_tail_calls() {
    let output = inflexible(&["run", "tests/fixtures/run/tailLoop.ifx"]);
    assert!(output.status.success(), "stderr:\n{}", stderr(&output));
    assert_eq!(stdout(&output), "1000000\n");
}

#[test]
fn run_rejects_missing_files() {
    let output = inflexible(&["run", "nope.ifx"]);
    assert_eq!(exit_code(&output), Some(1));
    assert!(stderr(&output).contains("nope.ifx does not exist"));
}

#[test]
fn test_runs_every_public_function_of_the_tests_folder() {
    let output = inflexible(&["test", "../../examples/types/records"]);
    assert!(output.status.success(), "stderr:\n{}", stderr(&output));
    assert_eq!(
        stdout(&output),
        "PASS tests/userTest.ifx createsValidUser\n\
         PASS tests/userTest.ifx rejectsNegativeAge\n\
         2 passed, 0 failed\n"
    );

    let output = inflexible(&["test", "../../examples/testing/unitTests"]);
    assert!(output.status.success(), "stderr:\n{}", stderr(&output));
    assert!(
        stdout(&output).ends_with("4 passed, 0 failed\n"),
        "{}",
        stdout(&output)
    );
}

#[test]
fn test_reports_failures_and_fatal_errors() {
    let output = inflexible(&["test", "tests/fixtures/failingTests"]);
    assert_eq!(exit_code(&output), Some(1), "stderr:\n{}", stderr(&output));
    let text = stdout(&output);
    assert!(
        text.starts_with("PASS tests/mathTest.ifx addsNumbers\n"),
        "{text}"
    );
    assert!(
        text.contains("FAIL tests/mathTest.ifx dividesByZero\n  fatal error: division by zero at tests/fixtures/failingTests/tests/mathTest.ifx:6:15\n"),
        "{text}"
    );
    // A fatal error inside a helper shows the calls that led to it (decision 0030).
    assert!(
        text.contains("FAIL tests/mathTest.ifx dividesByZeroInsideHelper\n  fatal error: division by zero at tests/fixtures/failingTests/tests/mathTest.ifx:19:3\n  in `half` at tests/fixtures/failingTests/tests/mathTest.ifx:19:3\n  called from `dividesByZeroInsideHelper` at tests/fixtures/failingTests/tests/mathTest.ifx:14:15\n"),
        "{text}"
    );
    assert!(
        text.contains("FAIL tests/mathTest.ifx wrongSum\n  "),
        "{text}"
    );
    assert!(text.ends_with("1 passed, 3 failed\n"), "{text}");
}

#[test]
fn run_reads_the_system_clock_and_zone() {
    let output = Command::new(env!("CARGO_BIN_EXE_inflexible"))
        .args(["run", "tests/fixtures/run/systemClock.ifx"])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .env("TZ", "Asia/Tokyo")
        .output()
        .expect("inflexible binary runs");
    assert!(output.status.success(), "stderr:\n{}", stderr(&output));
    assert_eq!(stdout(&output), "the clock is the system's\nAsia/Tokyo\n");
}

#[test]
fn test_requires_a_tests_folder() {
    let output = inflexible(&["test", "tests/fixtures/run"]);
    assert_eq!(exit_code(&output), Some(1));
    assert!(stderr(&output).contains("tests/fixtures/run/tests does not exist"));
}

#[test]
fn run_refuses_a_match_that_misses_a_case() {
    let output = inflexible(&["run", "tests/fixtures/run/nonExhaustiveMatch.ifx"]);
    assert_eq!(exit_code(&output), Some(1), "stderr:\n{}", stderr(&output));
    let errors = stderr(&output);
    assert!(
        errors.contains("error: this `match` does not cover every `Int`"),
        "{errors}"
    );
    assert!(errors.contains("nonExhaustiveMatch.ifx:6:3"), "{errors}");
    assert!(stdout(&output).is_empty(), "nothing runs");
}

#[test]
fn run_refuses_a_program_with_type_errors() {
    let output = inflexible(&["run", "tests/fixtures/run/typeError.ifx"]);
    assert_eq!(exit_code(&output), Some(1), "stderr:\n{}", stderr(&output));
    let errors = stderr(&output);
    assert!(
        errors.contains("error: argument 1 of `console::print` must be `String`, found `Int`"),
        "{errors}"
    );
    assert!(errors.contains("typeError.ifx:2:17"), "{errors}");
    assert!(stdout(&output).is_empty(), "nothing runs");
}

/// A copy of a fixture folder in a fresh temporary folder, for commands that write files.
fn scratch_copy(fixture: &str, name: &str) -> std::path::PathBuf {
    let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(fixture);
    let target = std::env::temp_dir().join(format!("inflexible-cli-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&target);
    std::fs::create_dir_all(&target).expect("temporary folder");
    for entry in std::fs::read_dir(&source).expect("fixture folder") {
        let path = entry.expect("entry").path();
        std::fs::copy(&path, target.join(path.file_name().expect("file name"))).expect("copy");
    }
    target
}

#[test]
fn check_and_run_report_formatting_errors() {
    let output = inflexible(&["check", "tests/fixtures/fmt/messy"]);
    assert_eq!(exit_code(&output), Some(1), "stderr:\n{}", stderr(&output));
    let errors = stderr(&output);
    assert!(
        errors.contains("error: a blank line is expected between declarations"),
        "{errors}"
    );
    assert!(
        errors.contains("error: expected 2 spaces of indentation"),
        "{errors}"
    );
    assert!(
        errors.contains("error: this spans 3 lines in canonical form"),
        "{errors}"
    );
    assert!(
        errors.contains("run `inflexible fmt` to format the file"),
        "{errors}"
    );
    let output = inflexible(&["run", "tests/fixtures/fmt/messy/main.ifx"]);
    assert_eq!(exit_code(&output), Some(1), "stderr:\n{}", stderr(&output));
}

#[test]
fn fmt_check_lists_the_files_that_are_not_canonical() {
    let output = inflexible(&["fmt", "--check", "tests/fixtures/fmt/messy"]);
    assert_eq!(exit_code(&output), Some(1), "stderr:\n{}", stderr(&output));
    assert_eq!(
        stdout(&output),
        "not formatted: tests/fixtures/fmt/messy/greeting.ifx\n\
         not formatted: tests/fixtures/fmt/messy/main.ifx\n\
         2 files are not formatted; run `inflexible fmt` to format\n"
    );
    let output = inflexible(&["fmt", "--check", "../../examples"]);
    assert!(output.status.success(), "stdout:\n{}", stdout(&output));
    assert!(stdout(&output).ends_with("all formatted\n"));
}

#[test]
fn fmt_rewrites_files_in_place() {
    let folder = scratch_copy("tests/fixtures/fmt/messy", "fmt");
    let path = folder.to_string_lossy().into_owned();
    let output = inflexible(&["fmt", &path]);
    assert!(output.status.success(), "stderr:\n{}", stderr(&output));
    assert!(stdout(&output).ends_with("2 files checked, 2 rewritten\n"));
    assert_eq!(
        std::fs::read_to_string(folder.join("main.ifx")).expect("main.ifx"),
        "import greeting\n\npub fn main(console: Console) -> Unit {\n  console.print(greeting::hello(\"world\"))\n}\n"
    );
    let output = inflexible(&["check", &path]);
    assert!(output.status.success(), "stderr:\n{}", stderr(&output));
    let output = inflexible(&["fmt", &folder.join("main.ifx").to_string_lossy()]);
    assert_eq!(stdout(&output), "1 file checked, 0 rewritten\n");
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn fmt_refuses_files_with_syntax_errors() {
    let folder = scratch_copy("tests/fixtures/fmt/broken", "fmt-broken");
    let file = folder.join("main.ifx");
    let before = std::fs::read_to_string(&file).expect("main.ifx");
    let output = inflexible(&["fmt", &file.to_string_lossy()]);
    assert_eq!(exit_code(&output), Some(1), "stdout:\n{}", stdout(&output));
    assert!(stderr(&output).contains("error: unclosed `(`"));
    assert!(stderr(&output).contains("was not formatted: fix its errors first"));
    assert_eq!(std::fs::read_to_string(&file).expect("main.ifx"), before);
    let _ = std::fs::remove_dir_all(&folder);
}

// ----- resources (decision 0024) ------------------------------------------------------------

#[test]
fn run_test_and_check_find_the_resources_folder_of_the_project() {
    let output = inflexible(&["run", "tests/fixtures/resources/main.ifx"]);
    assert!(output.status.success(), "stderr:\n{}", stderr(&output));
    assert_eq!(stdout(&output), "demo listens on 8080\n");

    let output = inflexible(&["test", "tests/fixtures/resources"]);
    assert!(output.status.success(), "stderr:\n{}", stderr(&output));
    assert!(stdout(&output).contains("PASS tests/configTest.ifx loadsTheConfiguration"));

    let output = inflexible(&["check", "tests/fixtures/resources"]);
    assert!(output.status.success(), "stderr:\n{}", stderr(&output));
    // A single file is checked with the resources of its project, too.
    let output = inflexible(&["check", "tests/fixtures/resources/tests/configTest.ifx"]);
    assert!(output.status.success(), "stderr:\n{}", stderr(&output));
    let output = inflexible(&["check", "tests/fixtures/resources/main.ifx"]);
    assert!(output.status.success(), "stderr:\n{}", stderr(&output));
}

/// A copy of the `resources` fixture, with `config.yaml` replaced by `yaml` (or removed).
fn resources_project(name: &str, yaml: Option<&str>) -> std::path::PathBuf {
    let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/resources");
    let target = std::env::temp_dir().join(format!("inflexible-cli-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&target);
    std::fs::create_dir_all(target.join("resources")).expect("temporary folder");
    for file in ["main.ifx", "config.ifx"] {
        std::fs::copy(source.join(file), target.join(file)).expect("copy");
    }
    if let Some(yaml) = yaml {
        std::fs::write(target.join("resources/config.yaml"), yaml).expect("write");
    }
    target
}

#[test]
fn check_and_run_report_errors_inside_a_resource() {
    let project = resources_project("yaml-error", Some("name: demo\nports: [1, 2]\n"));
    let main = project.join("main.ifx");
    for args in [
        vec!["check", project.to_str().expect("utf-8 path")],
        vec!["run", main.to_str().expect("utf-8 path")],
    ] {
        let output = inflexible(&args);
        assert_eq!(exit_code(&output), Some(1), "{args:?}");
        let errors = stderr(&output);
        assert!(
            errors.contains(
                "`resources/config.yaml` is not valid YAML: flow collections are not supported"
            ),
            "{errors}"
        );
        // The second error points into the YAML file itself.
        assert!(errors.contains("resources/config.yaml:2:8"), "{errors}");
        assert!(errors.contains("ports: [1, 2]"), "{errors}");
        assert!(errors.contains("found 2 errors in 2 files"), "{errors}");
    }
    let _ = std::fs::remove_dir_all(&project);
}

#[test]
fn a_missing_resource_is_a_compile_error() {
    let project = resources_project("no-yaml", None);
    let output = inflexible(&["check", project.to_str().expect("utf-8 path")]);
    assert_eq!(exit_code(&output), Some(1));
    let errors = stderr(&output);
    assert!(
        errors.contains("error: resource `config.yaml` not found"),
        "{errors}"
    );
    assert!(
        errors.contains("no file `resources/config.yaml`"),
        "{errors}"
    );
    let _ = std::fs::remove_dir_all(&project);
}

// ----- the world outside the program: output, input, files, environment ------------------------

/// Runs `file` (a path inside this crate) with `args`, feeding `input` to its standard input.
fn run_with_input(file: &str, args: &[&str], input: &str) -> Output {
    use std::io::Write;
    use std::process::Stdio;
    let mut child = Command::new(env!("CARGO_BIN_EXE_inflexible"))
        .arg("run")
        .arg(file)
        .args(args)
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("inflexible binary runs");
    let mut stdin = child.stdin.take().expect("piped stdin");
    stdin.write_all(input.as_bytes()).expect("write stdin");
    drop(stdin);
    child.wait_with_output().expect("inflexible finishes")
}

#[test]
fn run_prints_lines_to_standard_output() {
    let output = inflexible(&["run", "tests/fixtures/run/print.ifx"]);
    assert!(output.status.success(), "stderr:\n{}", stderr(&output));
    assert_eq!(stdout(&output), "hello\n\ntab\there\nolá, mundo\na\nb\n");
}

#[test]
fn run_reads_lines_until_the_end_of_input() {
    let output = run_with_input(
        "tests/fixtures/run/readLine.ifx",
        &[],
        "one\n\r\ntwo\r\nlast",
    );
    assert!(output.status.success(), "stderr:\n{}", stderr(&output));
    assert_eq!(
        stdout(&output),
        "1: [one]\n2: []\n3: [two]\n4: [last]\nend of input\n"
    );
    let output = run_with_input("tests/fixtures/run/readLine.ifx", &[], "");
    assert_eq!(stdout(&output), "end of input\n");
}

#[test]
fn run_writes_and_reads_files_and_reports_failures_as_err() {
    let folder = std::env::temp_dir().join(format!("inflexible-cli-files-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).expect("temporary folder");
    let output = inflexible(&[
        "run",
        "tests/fixtures/run/fileAccess.ifx",
        &folder.to_string_lossy(),
    ]);
    assert!(output.status.success(), "stderr:\n{}", stderr(&output));
    assert_eq!(
        stdout(&output),
        "written\nfirst line\nsecond line\nreplaced\nreplaced\n\
         error message ok\nerror message ok\n"
    );
    assert_eq!(
        std::fs::read_to_string(folder.join("note.txt")).expect("the file was written"),
        "replaced"
    );
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn run_reads_environment_variables() {
    let run = |set: Option<&str>| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_inflexible"));
        command
            .args([
                "run",
                "tests/fixtures/run/variable.ifx",
                "INFLEXIBLE_TEST_VARIABLE",
            ])
            .current_dir(env!("CARGO_MANIFEST_DIR"));
        match set {
            Some(value) => command.env("INFLEXIBLE_TEST_VARIABLE", value),
            None => command.env_remove("INFLEXIBLE_TEST_VARIABLE"),
        };
        command.output().expect("inflexible binary runs")
    };
    let output = run(Some("blue"));
    assert!(output.status.success(), "stderr:\n{}", stderr(&output));
    assert_eq!(stdout(&output), "INFLEXIBLE_TEST_VARIABLE is blue\n");
    let output = run(None);
    assert!(output.status.success(), "stderr:\n{}", stderr(&output));
    assert_eq!(stdout(&output), "INFLEXIBLE_TEST_VARIABLE is not set\n");
}

// ----- the fake capabilities of a test (decision 0032) ---------------------------------------

/// What `inflexible test tests/fixtures/testFakes` prints. The WebAssembly test of the same file
/// (`inflexible-wasm`, `the_same_fakes_give_the_same_results_as_the_cli`) expects the same names
/// and results.
#[test]
fn test_builds_the_fake_capabilities_it_uses() {
    let output = inflexible(&["test", "tests/fixtures/testFakes"]);
    assert!(output.status.success(), "stdout:\n{}", stdout(&output));
    assert_eq!(
        stdout(&output),
        "PASS tests/fakesTest.ifx clockSaysWhatItWasTold\n\
         PASS tests/fakesTest.ifx consoleGivesItsLines\n\
         PASS tests/fakesTest.ifx envIsExactlyWhatWasConfigured\n\
         PASS tests/fakesTest.ifx filesAreTheOnesConfigured\n\
         PASS tests/fakesTest.ifx netAnswersTheRequest\n\
         PASS tests/fakesTest.ifx netChecksTheRequestFirst\n\
         PASS tests/fakesTest.ifx netPassesOnFailedConnection\n\
         PASS tests/fakesTest.ifx printedLinesAreKeptApart\n\
         PASS tests/fakesTest.ifx processRunsWhatWasConfigured\n\
         PASS tests/fakesTest.ifx randomHandsOutTheNumbers\n\
         10 passed, 0 failed\n"
    );
}

#[test]
fn test_fails_on_what_a_fake_was_not_told() {
    let output = inflexible(&["test", "tests/fixtures/failingFakes"]);
    assert_eq!(exit_code(&output), Some(1), "stderr:\n{}", stderr(&output));
    let text = stdout(&output);
    let folder = "tests/fixtures/failingFakes";
    // A call that was not configured is a fatal error of the test, with its stack trace.
    assert!(
        text.contains(&format!(
            "FAIL tests/failingTest.ifx unexpectedRequest\n\
             \x20 fatal error: test::net: unexpected request at {folder}/app.ifx:3:18\n\
             \x20   GET https://example.com/b\n\
             \x20 expected one of these (none used yet):\n\
             \x20   GET https://example.com/a\n\
             \x20 in `status` at {folder}/app.ifx:3:18\n\
             \x20 called from `unexpectedRequest` at {folder}/tests/failingTest.ifx:15:15\n"
        )),
        "{text}"
    );
    // An exchange that was never used fails a test that returned `Ok`.
    assert!(
        text.contains(
            "FAIL tests/failingTest.ifx unusedExchange\n\
             \x20 test::net: 1 of 2 exchanges was never used: GET https://example.com/b\n"
        ),
        "{text}"
    );
    // A test that returned `Err` keeps its own message, even with an exchange left over.
    assert!(
        text.contains(
            "FAIL tests/failingTest.ifx failedTestKeepsItsOwnMessage\n\x20 expected Ok(404), found Ok(200)\n"
        ),
        "{text}"
    );
    assert!(
        text.contains("  fatal error: test::random: random.int was called a 2nd time, but only 1 integer was configured at "),
        "{text}"
    );
    assert!(
        text.contains("  fatal error: test::random: random.int(1, 7) was given 9, the 1st integer configured, which it could never return (it gives 1 up to 6) at "),
        "{text}"
    );
    assert!(
        text.contains("  fatal error: test::files: the path \"a.txt\" is configured twice at "),
        "{text}"
    );
    // A test that asks for a capability as a parameter does not compile.
    assert!(
        text.contains("FAIL tests/parameterTest.ifx (does not compile)\n"),
        "{text}"
    );
    let errors = stderr(&output);
    assert!(
        errors
            .contains("the test `asksForConsole` asks for the capability `Console` as a parameter")
            && errors.contains("let console = test::console([])"),
        "{errors}"
    );
    assert!(
        text.ends_with("0 passed, 6 failed, 1 file did not compile\n"),
        "{text}"
    );
}

#[test]
fn run_explains_the_old_entry_point_and_the_removed_modules() {
    let folder = scratch_copy("tests/fixtures/run", "old-main");
    std::fs::write(
        folder.join("old.ifx"),
        "import io\n\npub fn main(system: System) -> Unit {\n  system.console().print(\"hi\")\n}\n",
    )
    .expect("write");
    let output = inflexible(&["run", &folder.join("old.ifx").to_string_lossy()]);
    assert_eq!(exit_code(&output), Some(1), "stderr:\n{}", stderr(&output));
    let errors = stderr(&output);
    assert!(
        errors.contains("error: there is no `System` any more"),
        "{errors}"
    );
    assert!(
        errors.contains("write `pub fn main(console: Console) -> Unit`"),
        "{errors}"
    );
    assert!(errors.contains("error: unknown module `io`"), "{errors}");
    assert!(errors.contains("`console: Console` prints"), "{errors}");
    let _ = std::fs::remove_dir_all(&folder);
}

// ----- robustness ---------------------------------------------------------------------------

/// A fresh temporary folder holding a single `main.ifx` with `source`.
fn scratch_file(name: &str, source: &str) -> std::path::PathBuf {
    let folder = std::env::temp_dir().join(format!("inflexible-cli-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).expect("temporary folder");
    let file = folder.join("main.ifx");
    std::fs::write(&file, source).expect("write main.ifx");
    file
}

#[test]
fn check_and_fmt_survive_deeply_nested_source() {
    // 5,000 nested parentheses overflowed the 8 MiB main thread in `check` and `fmt`, while
    // `run` (on a bigger stack) reported the long line as it should.
    let depth = 5_000;
    let source = format!(
        "pub fn main(console: Console) -> Unit {{\n  let x = {}1{}\n  console.print(x.toString())\n}}\n",
        "(".repeat(depth),
        ")".repeat(depth)
    );
    let file = scratch_file("deep", &source);
    let path = file.to_string_lossy().into_owned();
    for command in ["check", "run"] {
        let output = inflexible(&[command, &path]);
        assert_eq!(
            exit_code(&output),
            Some(1),
            "{command}:\n{}",
            stderr(&output)
        );
        assert!(
            stderr(&output).contains("columns long"),
            "{}",
            stderr(&output)
        );
    }
    for _ in 0..2 {
        let output = inflexible(&["fmt", &path]);
        assert!(output.status.success(), "fmt:\n{}", stderr(&output));
    }
    let output = inflexible(&["fmt", "--check", &path]);
    assert!(output.status.success(), "fmt --check:\n{}", stdout(&output));
    let _ = std::fs::remove_dir_all(file.parent().expect("folder"));
}

#[test]
fn arguments_that_are_not_utf8_are_reported() {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        let name = std::ffi::OsStr::from_bytes(b"\xff.ifx");
        let output = Command::new(env!("CARGO_BIN_EXE_inflexible"))
            .arg("run")
            .arg(name)
            .output()
            .expect("inflexible binary runs");
        assert_eq!(exit_code(&output), Some(1), "{}", stderr(&output));
        assert!(
            stderr(&output).contains("is not valid UTF-8"),
            "{}",
            stderr(&output)
        );
    }
}

// ----- the network (decision 0031) ----------------------------------------------------------

/// A server on an ephemeral port of 127.0.0.1 that answers `connections` requests, one per
/// connection, and stops. What it answers depends on the path:
///
/// - `/echo`: 200 with the request's head as text (lines joined by `\n`) and a header of its own;
/// - `/notes`: 201 with the request's body, and its `Content-Type`;
/// - `/empty`: 200 with an empty body;
/// - anything else: 404 with "no such page".
///
/// Returns the base URL, `http://127.0.0.1:<port>`.
fn http_server(connections: usize) -> String {
    use std::io::{BufRead, BufReader, Read, Write};

    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a free port");
    let port = listener.local_addr().expect("an address").port();
    std::thread::spawn(move || {
        for stream in listener.incoming().take(connections) {
            let Ok(mut stream) = stream else { continue };
            let mut reader = BufReader::new(stream.try_clone().expect("a second handle"));
            let mut head = Vec::new();
            let mut length = 0;
            let mut content_type = String::new();
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                    break;
                }
                let line = line.trim_end().to_string();
                let lower = line.to_ascii_lowercase();
                if let Some(value) = lower.strip_prefix("content-length:") {
                    length = value.trim().parse().unwrap_or(0);
                }
                if lower.starts_with("content-type:") {
                    content_type = line["content-type:".len()..].trim().to_string();
                }
                head.push(line);
            }
            let mut body = vec![0; length];
            let _ = reader.read_exact(&mut body);
            let path = head
                .first()
                .and_then(|line| line.split(' ').nth(1))
                .unwrap_or("")
                .to_string();
            let (status, extra, answer) = match path.as_str() {
                "/echo" => (
                    "200 OK",
                    "X-Served-By: the test\r\n".to_string(),
                    head.join("\n"),
                ),
                "/notes" => (
                    "201 Created",
                    format!("Content-Type: {content_type}\r\n"),
                    String::from_utf8_lossy(&body).into_owned(),
                ),
                "/empty" => ("200 OK", String::new(), String::new()),
                _ => ("404 Not Found", String::new(), "no such page".to_string()),
            };
            let response = format!(
                "HTTP/1.1 {status}\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{answer}",
                answer.len()
            );
            let _ = stream.write_all(response.as_bytes());
        }
    });
    format!("http://127.0.0.1:{port}")
}

/// Runs `inflexible run <file> [args]` without the proxies of the environment, which would
/// take the requests to 127.0.0.1 somewhere else.
fn run_offline(file: &str, args: &[&str]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_inflexible"));
    command
        .arg("run")
        .arg(file)
        .args(args)
        .current_dir(env!("CARGO_MANIFEST_DIR"));
    for variable in [
        "ALL_PROXY",
        "all_proxy",
        "HTTPS_PROXY",
        "https_proxy",
        "HTTP_PROXY",
        "http_proxy",
    ] {
        command.env_remove(variable);
    }
    command.output().expect("inflexible binary runs")
}

/// A port of 127.0.0.1 where nothing listens.
fn closed_port() -> u16 {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a free port");
    listener.local_addr().expect("an address").port()
}

#[test]
fn run_sends_a_get_with_its_headers_and_prints_the_response() {
    let base = http_server(1);
    let output = run_offline("tests/fixtures/net/get.ifx", &[&format!("{base}/echo")]);
    assert!(output.status.success(), "stderr:\n{}", stderr(&output));
    assert_eq!(stderr(&output), "");
    let text = stdout(&output);
    let lines: Vec<&str> = text.lines().collect();
    // The status, then the response headers sorted by name, with lowercase names.
    assert_eq!(
        lines[..5],
        [
            "status 200",
            "connection: close",
            &format!("content-length: {}", lines[4..].join("\n").len()),
            "x-served-by: the test",
            "GET /echo HTTP/1.1",
        ],
        "{text}"
    );
    // The request as the server received it: the program's headers, the ones HTTP needs and
    // the default `User-Agent`, nothing else.
    let mut request: Vec<String> = lines[5..]
        .iter()
        .map(|line| line.to_ascii_lowercase())
        .collect();
    request.sort();
    assert_eq!(
        request,
        [
            "accept: text/plain".to_string(),
            format!("host: {}", base.trim_start_matches("http://")),
            format!("user-agent: inflexible/{}", env!("CARGO_PKG_VERSION")),
            "x-request-id: 42".to_string(),
        ],
        "{text}"
    );
}

#[test]
fn run_posts_json_and_decodes_the_answer() {
    let base = http_server(1);
    let output = run_offline("tests/fixtures/net/post.ifx", &[&format!("{base}/notes")]);
    assert!(output.status.success(), "stderr:\n{}", stderr(&output));
    assert_eq!(stderr(&output), "");
    // The server answers with the body it received, which the program decodes with `fromJson`.
    assert_eq!(stdout(&output), "saved: buy milk\n");
}

#[test]
fn run_gets_a_404_as_a_response() {
    let base = http_server(1);
    let output = run_offline("tests/fixtures/net/post.ifx", &[&format!("{base}/missing")]);
    assert!(output.status.success(), "stderr:\n{}", stderr(&output));
    assert_eq!(stdout(&output), "");
    assert_eq!(stderr(&output), "the server answered 404: no such page\n");
}

#[test]
fn run_reports_a_refused_connection_as_err() {
    let url = format!("http://127.0.0.1:{}/notes", closed_port());
    let output = run_offline("tests/fixtures/net/post.ifx", &[&url]);
    assert!(output.status.success(), "stderr:\n{}", stderr(&output));
    assert_eq!(stdout(&output), "");
    assert_eq!(
        stderr(&output),
        format!("cannot send POST {url}: connection refused\n")
    );
}

#[test]
fn run_reports_a_request_that_cannot_be_sent_as_err() {
    let output = run_offline("tests/fixtures/net/get.ifx", &["localhost:8080/echo"]);
    assert!(output.status.success(), "stderr:\n{}", stderr(&output));
    assert_eq!(
        stderr(&output),
        "cannot send GET localhost:8080/echo: the URL must start with http:// or https://\n"
    );
    let output = run_offline(
        "tests/fixtures/net/get.ifx",
        &["http://inflexible-no-such-host.invalid/"],
    );
    assert!(output.status.success(), "stderr:\n{}", stderr(&output));
    let errors = stderr(&output);
    assert!(
        errors.starts_with("cannot send GET http://inflexible-no-such-host.invalid/: "),
        "{errors}"
    );
    assert_eq!(errors.lines().count(), 1, "{errors}");
}

#[test]
fn run_shows_the_stack_trace_of_a_fatal_error_after_a_request() {
    let base = http_server(1);
    let output = run_offline("tests/fixtures/net/fatal.ifx", &[&format!("{base}/empty")]);
    assert_eq!(exit_code(&output), Some(2), "stderr:\n{}", stderr(&output));
    let errors = stderr(&output);
    let file = "tests/fixtures/net/fatal.ifx";
    assert!(
        errors.contains("error: fatal error: division by zero"),
        "{errors}"
    );
    // `describe` calls `perCharacter` in tail position, so it left no line (SPEC 7.3).
    assert!(
        errors.contains(&format!(
            "= in `perCharacter` at {file}:16:5\n     called from `main` at {file}:4:17\n"
        )),
        "{errors}"
    );
}

#[test]
fn run_uses_regular_expressions_and_graphemes() {
    let folder = "../inflexible-eval/tests/fixtures/regex";
    let output = inflexible(&["run", &format!("{folder}/main.ifx")]);
    assert!(output.status.success(), "stderr:\n{}", stderr(&output));
    let expected = std::fs::read_to_string(format!("{folder}/output.txt")).expect("output.txt");
    assert_eq!(stdout(&output), expected);
}

#[test]
fn a_wrong_pattern_is_a_compile_error_inside_the_pattern() {
    let output = inflexible(&["check", "tests/fixtures/wrongPattern"]);
    assert_eq!(exit_code(&output), Some(1));
    let errors = stderr(&output);
    assert!(
        errors.contains("error: `^(\\d{4})-(\\d{2}$` is not a valid pattern"),
        "{errors}"
    );
    assert!(
        errors.contains("wrongPattern/main.ifx:2:39"),
        "the error is at the second group: {errors}"
    );
    assert!(
        errors.contains("let re = regex::pattern(\"^(\\\\d\\{4})-(\\\\d\\{2}$\")"),
        "{errors}"
    );
    assert!(errors.contains("^ this group is never closed"), "{errors}");
    assert!(errors.contains("= help: add the missing `)`"), "{errors}");
    assert!(errors.contains("is not a pattern"), "{errors}");
    assert!(errors.contains("this is only fixed text"), "{errors}");
    assert!(errors.contains("found 2 errors in 1 file"), "{errors}");
}
