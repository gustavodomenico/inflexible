//! Stack traces of fatal errors (decision 0030): the calls that led to the error, innermost
//! first, collected only when the error happens.

use std::collections::BTreeMap;

use inflexible_eval::{BufferedHost, Fatal, Program, RunOptions, load, run_main};

fn load_project(files: &[(&str, &str)]) -> Program {
    let sources: BTreeMap<String, String> = files
        .iter()
        .map(|(path, text)| (path.to_string(), text.to_string()))
        .collect();
    load("main.ifx", &sources).unwrap_or_else(|errors| {
        let messages: Vec<String> = errors
            .iter()
            .flat_map(|file| file.diagnostics.iter().map(|d| d.message.clone()))
            .collect();
        panic!("unexpected errors: {messages:#?}")
    })
}

/// Runs `main` of the project, which must stop with a fatal error, and returns the error and
/// its trace, each line with its location as `file:line:column`.
fn trace_of(files: &[(&str, &str)], options: &RunOptions) -> (Fatal, Vec<String>) {
    let program = load_project(files);
    let mut host = BufferedHost::default();
    let fatal = run_main(&program, &mut host, options).expect_err("a fatal error");
    let lines = fatal
        .trace_lines(&program)
        .iter()
        .map(|line| {
            let at = line.location.as_ref().map(|(module, span)| {
                let source = program.source(module).expect("a source");
                let at = source.location(span.start);
                format!("{}:{}:{}", source.name(), at.line, at.column)
            });
            line.describe(at.as_deref())
        })
        .collect();
    (fatal, lines)
}

fn trace(main: &str) -> Vec<String> {
    trace_of(&[("main.ifx", main)], &RunOptions::default()).1
}

#[test]
fn a_trace_lists_the_calls_innermost_first() {
    let main = "\
pub fn main(console: Console) -> Unit {
  console.print(report([]))
}

fn report(xs: List(Int)) -> String {
  let mean = average(xs)
  \"mean: {mean}\"
}

fn average(xs: List(Int)) -> Int {
  let total = xs.fold(0, fn(acc, x) { acc + x })
  total / xs.length()
}
";
    assert_eq!(
        trace(main),
        [
            "in `average` at main.ifx:12:3",
            "called from `report` at main.ifx:6:14",
            "called from `main` at main.ifx:2:17",
        ]
    );
}

#[test]
fn an_error_in_main_itself_has_no_trace() {
    let main = "\
pub fn main(console: Console) -> Unit {
  let zero = 0
  console.print((1 / zero).toString())
}
";
    let (fatal, lines) = trace_of(&[("main.ifx", main)], &RunOptions::default());
    assert_eq!(fatal.message, "division by zero");
    assert!(lines.is_empty(), "{lines:?}");
}

#[test]
fn direct_recursion_collapses_into_one_line() {
    let main = "\
pub fn main(console: Console) -> Unit {
  console.print(sum(3_000_000).toString())
}

fn sum(n: Int) -> Int {
  match n {
    0 -> 0
    _ -> n + sum(n - 1)
  }
}
";
    let (fatal, lines) = trace_of(&[("main.ifx", main)], &RunOptions::default());
    assert_eq!(fatal.message, "stack overflow");
    assert_eq!(
        lines,
        [
            "in `sum` at main.ifx:8:14",
            "called from `sum` at main.ifx:8:14, repeated 1,999,998 times",
            "called from `main` at main.ifx:2:17",
        ]
    );
}

#[test]
fn recursion_that_ends_in_an_error_counts_its_levels() {
    let main = "\
pub fn main(console: Console) -> Unit {
  console.print(countdown(5).toString())
}

fn countdown(n: Int) -> Int {
  match n {
    0 -> 1 / n
    _ -> 1 + countdown(n - 1)
  }
}
";
    assert_eq!(
        trace(main),
        [
            "in `countdown` at main.ifx:7:10",
            "called from `countdown` at main.ifx:8:14, repeated 5 times",
            "called from `main` at main.ifx:2:17",
        ]
    );
}

#[test]
fn tail_calls_reuse_their_frame_and_do_not_appear() {
    // `start` calls `middle` in tail position, and `middle` calls `fail` in tail position: both
    // frames were replaced, so the error is reported as called from where `main` called
    // `start`.
    let main = "\
pub fn main(console: Console) -> Unit {
  console.print(start(3).toString())
}

fn start(n: Int) -> Int {
  middle(n - 1)
}

fn middle(n: Int) -> Int {
  fail(n)
}

fn fail(n: Int) -> Int {
  n / 0
}
";
    assert_eq!(
        trace(main),
        [
            "in `fail` at main.ifx:14:3",
            "called from `main` at main.ifx:2:17",
        ]
    );
}

#[test]
fn lambdas_are_named_after_the_function_they_are_written_in() {
    let main = "\
pub fn main(console: Console) -> Unit {
  let divided = [1, 0].map(fn(x) { 10 / x })
  console.print(divided.length().toString())
}
";
    assert_eq!(
        trace(main),
        [
            "in a lambda in `main` at main.ifx:2:36",
            "called from `main` at main.ifx:2:17",
        ]
    );
    let nested = "\
pub fn main(console: Console) -> Unit {
  let rows = [[1], [0]].map(fn(row) { scaled(row).reverse() })
  console.print(rows.length().toString())
}

fn scaled(row: List(Int)) -> List(Int) {
  let result = row.map(fn(x) { 10 / x })
  result
}
";
    assert_eq!(
        trace(nested),
        [
            "in a lambda in `scaled` at main.ifx:7:32",
            "called from `scaled` at main.ifx:7:16",
            "called from a lambda in `main` at main.ifx:2:39",
            "called from `main` at main.ifx:2:14",
        ]
    );
}

#[test]
fn callbacks_of_native_functions_keep_their_callers() {
    // `sort` is a native function that calls the comparison back: the trace goes through it
    // to the function that called `sort`.
    let main = "\
pub fn main(console: Console) -> Unit {
  console.print(sorted([3, 0, 2]).length().toString())
}

fn sorted(xs: List(Int)) -> List(Int) {
  let result = xs.sort(compareInverses)
  result
}

fn compareInverses(a: Int, b: Int) -> Order {
  let inverse = 60 / a
  inverse.compare(60 / b)
}
";
    assert_eq!(
        trace(main),
        [
            "in `compareInverses` at main.ifx:11:17",
            "called from `sorted` at main.ifx:6:16",
            "called from `main` at main.ifx:2:17",
        ]
    );
}

#[test]
fn calls_across_modules_point_at_their_own_files() {
    let main = "\
import stats

pub fn main(console: Console) -> Unit {
  console.print(stats::mean([]).toString())
}
";
    let stats = "\
pub fn mean(xs: List(Int)) -> Int {
  let total = sum(xs)
  total / xs.length()
}

fn sum(xs: List(Int)) -> Int {
  xs.fold(0, fn(acc, x) { acc + x })
}
";
    let (_, lines) = trace_of(
        &[("main.ifx", main), ("stats.ifx", stats)],
        &RunOptions::default(),
    );
    assert_eq!(
        lines,
        [
            "in `mean` at stats.ifx:3:3",
            "called from `main` at main.ifx:4:17",
        ]
    );
}

#[test]
fn constants_are_named_in_the_trace() {
    let main = "\
let zero: Int = 0

let broken: Int = 10 / zero

pub fn main(console: Console) -> Unit {
  console.print(scaled(2).toString())
}

fn scaled(n: Int) -> Int {
  n * broken
}
";
    assert_eq!(
        trace(main),
        [
            "in the constant `broken` at main.ifx:3:19",
            "called from `scaled` at main.ifx:10:7",
            "called from `main` at main.ifx:6:17",
        ]
    );
}

#[test]
fn a_long_trace_keeps_both_ends_and_counts_the_rest() {
    // Two functions calling each other never repeat the line before, so nothing collapses:
    // the trace keeps the calls nearest to the error and to `main`, and counts the others.
    let main = "\
pub fn main(console: Console) -> Unit {
  console.print(ping(100_001).toString())
}

fn ping(n: Int) -> Int {
  1 + pong(n - 1)
}

fn pong(n: Int) -> Int {
  match n {
    0 -> 1 / n
    _ -> 1 + ping(n - 1)
  }
}
";
    let lines = trace(main);
    assert_eq!(lines.len(), 1 + 20 + 1 + 10, "{lines:#?}");
    assert_eq!(lines[0], "in `pong` at main.ifx:11:10");
    assert_eq!(lines[1], "called from `ping` at main.ifx:6:7");
    assert_eq!(lines[2], "called from `pong` at main.ifx:12:14");
    // 100,002 callers: `main`, then 100,001 of `ping` and `pong`; 30 of them are shown.
    assert_eq!(lines[21], "... 99,972 more calls ...");
    assert_eq!(lines[31], "called from `main` at main.ifx:2:17");
}

#[test]
fn the_step_limit_has_a_trace_too() {
    let main = "\
pub fn main(console: Console) -> Unit {
  console.print(outer().toString())
}

fn outer() -> Int {
  1 + spin(0)
}

fn spin(n: Int) -> Int {
  spin(n + 1)
}
";
    let options = RunOptions {
        max_steps: Some(10_000),
        ..RunOptions::default()
    };
    let (fatal, lines) = trace_of(&[("main.ifx", main)], &options);
    assert!(fatal.message.starts_with("the program ran too long"));
    assert_eq!(
        lines[1..],
        [
            "called from `outer` at main.ifx:6:7",
            "called from `main` at main.ifx:2:17"
        ]
    );
    assert!(lines[0].starts_with("in `spin`"), "{lines:?}");
}
