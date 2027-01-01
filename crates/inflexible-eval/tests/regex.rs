//! Regular expressions (decision 0036) through `run_main`: one program that uses every function
//! and the edge cases of the decision, with its expected output in `tests/fixtures/regex/`. The
//! CLI and the WebAssembly build run the same program and compare with the same file.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use inflexible_eval::{BufferedHost, RunOptions, load, run_main};

fn fixture(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/regex");
    fs::read_to_string(path.join(name)).expect("readable fixture")
}

fn output(main: &str) -> String {
    let sources = BTreeMap::from([("main.ifx".to_string(), main.to_string())]);
    let program = load("main.ifx", &sources).unwrap_or_else(|errors| {
        let messages: Vec<String> = errors
            .iter()
            .flat_map(|file| file.diagnostics.iter().map(|d| d.message.clone()))
            .collect();
        panic!("unexpected errors: {messages:#?}")
    });
    let mut host = BufferedHost::default();
    run_main(&program, &mut host, &RunOptions::default()).expect("the program runs");
    host.output
}

#[test]
fn the_program_of_the_decision_prints_what_the_fixture_says() {
    assert_eq!(output(&fixture("main.ifx")), fixture("output.txt"));
}

#[test]
fn a_replacement_that_fails_stops_the_run() {
    let main = "\
pub fn main(console: Console) -> Unit {
  let digits = regex::pattern(\"\\\\d\")
  console.print(digits.replace(\"a1\", fn(_) { (1 / 0).toString() }))
}
";
    let sources = BTreeMap::from([("main.ifx".to_string(), main.to_string())]);
    let program = load("main.ifx", &sources).expect("compiles");
    let mut host = BufferedHost::default();
    let error = run_main(&program, &mut host, &RunOptions::default()).expect_err("fatal error");
    assert_eq!(error.message, "division by zero");
}
