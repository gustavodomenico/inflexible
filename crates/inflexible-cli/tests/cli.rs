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
fn check_accepts_every_example() {
    let output = inflexible(&["check", "../../examples"]);
    assert!(output.status.success(), "stderr:\n{}", stderr(&output));
    assert!(stdout(&output).contains("no errors"));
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
fn check_rejects_missing_paths() {
    let output = inflexible(&["check", "nope.ifx"]);
    assert!(!output.status.success());
    assert!(stderr(&output).contains("nope.ifx does not exist"));
}

#[test]
fn debug_tokens_prints_one_token_per_line() {
    let output = inflexible(&["debug", "tokens", "../../examples/fib.ifx"]);
    assert!(output.status.success(), "stderr:\n{}", stderr(&output));
    let tokens = stdout(&output);
    assert!(tokens.starts_with("   1:1    Import\n"));
    assert!(tokens.contains("LowerIdent(\"fibStep\")"));
    assert!(tokens.trim_end().ends_with("Eof"));
}
