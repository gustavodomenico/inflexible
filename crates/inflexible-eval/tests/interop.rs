//! The interpreter together with the stdlib: natives calling closures, stdlib types in
//! patterns, and error locations through native calls.

use std::collections::BTreeMap;

use inflexible_eval::{BufferedHost, Fatal, RunOptions, load, run_main};

fn run(source: &str, options: &RunOptions) -> (String, Result<(), Fatal>) {
    let files: BTreeMap<String, String> =
        BTreeMap::from([("main.ifx".to_string(), source.to_string())]);
    let program = match load("main.ifx", &files) {
        Ok(program) => program,
        Err(errors) => {
            let messages: Vec<&str> = errors
                .iter()
                .flat_map(|file| file.diagnostics.iter().map(|d| d.message.as_str()))
                .collect();
            panic!("unexpected errors: {messages:?}");
        }
    };
    let mut host = BufferedHost::default();
    let result = run_main(&program, &mut host, options);
    (host.output, result)
}

#[test]
fn natives_call_closures_and_function_values() {
    let source = "\
import entry
import int
import io
import order

pub fn main() -> Unit {
  let offset = 10
  let shifted = [1, 2, 3].map(fn(x) { x + offset })
  shifted.map(int::toString).each(io::print)
  let sorted = [3, 1, 2].sort(int::compare)
  io::print(sorted.fold(0, fn(acc, x) { acc * 10 + x }).toString())
  io::print(describe(1.compare(2)))
  io::print(key(entry::new(\"k\", 1)))
}

fn describe(o: Order) -> String {
  match o {
    order::Less -> \"less\"
    order::Equal -> \"equal\"
    order::Greater -> \"greater\"
  }
}

fn key(e: Entry(String, Int)) -> String {
  match e {
    entry::Entry(key: k, value: _) -> k
  }
}
";
    let (output, result) = run(source, &RunOptions::default());
    assert_eq!(result, Ok(()));
    assert_eq!(output, "11\n12\n13\n123\nless\nk\n");
}

#[test]
fn errors_inside_callbacks_point_at_the_lambda() {
    let source = "\
pub fn main() -> Unit {
  let xs = [1, 0].map(fn(x) { 10 / x })
  Unit
}
";
    let (_, result) = run(source, &RunOptions::default());
    let fatal = result.unwrap_err();
    assert_eq!(fatal.message, "division by zero");
    let (module, span) = fatal.location.expect("location");
    assert_eq!(module, "main");
    assert_eq!(&source[span.range()], "10 / x");
}

#[test]
fn native_errors_point_at_the_call() {
    let source = "\
import date

pub fn main() -> Unit {
  match date::new(9999, 12, 31) {
    Ok(last) -> {
      let next = last.addDays(1)
      Unit
    }
    Err(_) -> Unit
  }
}
";
    let (_, result) = run(source, &RunOptions::default());
    let fatal = result.unwrap_err();
    assert!(!fatal.internal);
    assert!(
        fatal.message.contains("date out of range"),
        "{}",
        fatal.message
    );
    let (_, span) = fatal.location.expect("location");
    assert_eq!(&source[span.range()], "last.addDays(1)");
}

#[test]
fn recursion_through_natives_counts_depth() {
    let source = "\
pub fn main() -> Unit {
  let n = depth(1000)
  Unit
}

fn depth(n: Int) -> Int {
  match n {
    0 -> 0
    _ -> [n].fold(0, fn(_, x) { depth(x - 1) })
  }
}
";
    let (_, result) = run(source, &RunOptions { max_depth: 200 });
    assert_eq!(result.unwrap_err().message, "stack overflow");
}
