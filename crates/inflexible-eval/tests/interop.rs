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
import order

pub fn main(system: System) -> Unit {
  let console = system.console()
  let offset = 10
  let shifted = [1, 2, 3].map(fn(x) { x + offset })
  shifted.map(int::toString).each(fn(line) { console.print(line) })
  let sorted = [3, 1, 2].sort(int::compare)
  console.print(sorted.fold(0, fn(acc, x) { acc * 10 + x }).toString())
  console.print(describe(1.compare(2)))
  console.print(key(entry::new(\"k\", 1)))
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
pub fn main(system: System) -> Unit {
  let console = system.console()
  let xs = [1, 0].map(fn(x) { 10 / x })
  console.print(xs.length().toString())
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

pub fn main(system: System) -> Unit {
  let console = system.console()
  match date::new(9999, 12, 31) {
    Ok(last) -> {
      let next = last.addDays(1)
      console.print(next.toString())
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
pub fn main(system: System) -> Unit {
  let console = system.console()
  console.print(depth(1000).toString())
}

fn depth(n: Int) -> Int {
  match n {
    0 -> 0
    _ -> [n].fold(0, fn(_, x) { depth(x - 1) })
  }
}
";
    let (_, result) = run(
        source,
        &RunOptions {
            max_depth: 200,
            ..RunOptions::default()
        },
    );
    assert_eq!(result.unwrap_err().message, "stack overflow");
}

/// Runs `task` on a thread with a stack of only 256 KiB: enough to load and run a small program,
/// far too little for a recursion that would use native stack at every level.
fn on_small_stack<T: Send + 'static>(task: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new()
        .stack_size(256 * 1024)
        .spawn(task)
        .expect("thread")
        .join()
        .expect("no crash")
}

#[test]
fn recursion_through_list_functions_uses_no_native_stack() {
    let source = "\
pub fn main(system: System) -> Unit {
  let console = system.console()
  console.print(viaMap(200_000, [1]).toString())
  console.print(viaFold(10_000).toString())
  console.print(viaFilter(10_000).length().toString())
  console.print(viaFind(10_000).withDefault(-1).toString())
  console.print(viaOption(10_000).withDefault(-1).toString())
  console.print(viaResult(10_000).toOption().withDefault(-1).toString())
  console.print(viaErrorCode(10_000).toString())
  viaEach(console, 10_000)
}

// The same list at every level: a new one would take a few kilobytes per level.
fn viaMap(n: Int, one: List(Int)) -> Int {
  match n {
    0 -> 0
    _ -> one.map(fn(x) { x + viaMap(n - 1, one) }).fold(0, fn(a, b) { a + b })
  }
}

fn viaFold(n: Int) -> Int {
  match n {
    0 -> 0
    _ -> [n].fold(1, fn(acc, x) { acc + viaFold(x - 1) })
  }
}

fn viaFilter(n: Int) -> List(Int) {
  match n {
    0 -> []
    _ -> [n].filter(fn(x) { viaFilter(x - 1).length() >= 0 })
  }
}

fn viaFind(n: Int) -> Option(Int) {
  match n {
    0 -> Some(0)
    _ -> [n].find(fn(x) { viaFind(x - 1) != None })
  }
}

fn viaOption(n: Int) -> Option(Int) {
  match n {
    0 -> Some(0)
    _ -> Some(n).map(fn(x) { viaOption(x - 1).withDefault(-1) + 1 })
  }
}

fn viaResult(n: Int) -> Result(Int, String) {
  match n {
    0 -> Ok(0)
    _ -> Ok(n).map(fn(x) { viaResult(x - 1).toOption().withDefault(-1) + 1 })
  }
}

fn viaError(n: Int) -> Result(String, Int) {
  match n {
    0 -> Err(0)
    _ -> Err(n).mapError(fn(x) { 1 + viaErrorCode(x - 1) })
  }
}

fn viaErrorCode(n: Int) -> Int {
  match viaError(n) {
    Ok(_) -> -1
    Err(code) -> code
  }
}

fn viaEach(console: Console, n: Int) -> Unit {
  match n {
    0 -> console.print(\"bottom\")
    _ -> [n].each(fn(x) { viaEach(console, x - 1) })
  }
}
";
    let (output, result) = on_small_stack(move || run(source, &RunOptions::default()));
    assert_eq!(result, Ok(()));
    assert_eq!(
        output,
        "200000\n10000\n1\n10000\n10000\n10000\n10000\nbottom\n"
    );
}

/// The list, option and result functions that call back behave the same whether they run
/// natively or as loops of the interpreter (which they do past a few nested callbacks, and
/// always when no native callback is allowed).
#[test]
fn list_functions_run_by_the_interpreter_behave_as_the_natives() {
    let programs = [
        // Results, including empty lists and the early exit of `find`.
        "\
import int

pub fn main(system: System) -> Unit {
  let console = system.console()
  let xs = [3, 1, 4, 1, 5]
  console.print(xs.map(fn(x) { x * 2 }).map(int::toString).join(\" \"))
  console.print(xs.map(twice).filter(isEven).length().toString())
  console.print(xs.find(fn(x) { x > 3 }).withDefault(0).toString())
  console.print(xs.find(fn(x) { x > 9 }).withDefault(0).toString())
  console.print(xs.fold(0, fn(acc, x) { acc * 10 + x }).toString())
  console.print(xs.fold(100, int::max).toString())
  console.print([].map(twice).length().toString())
  console.print(Some(2).map(twice).withDefault(0).toString())
  console.print(None.map(twice).withDefault(0).toString())
  console.print(Ok(2).map(twice).toOption().withDefault(0).toString())
  console.print(Err(\"no\").map(twice).toOption().withDefault(0).toString())
  console.print(errorOf(Err(2).mapError(twice)).toString())
  console.print(errorOf(Ok(2).mapError(twice)).toString())
  xs.each(fn(x) { console.print(x.toString()) })
}

fn twice(x: Int) -> Int {
  match x {
    0 -> 0
    _ -> x + x
  }
}

fn isEven(x: Int) -> Bool {
  x % 2 == 0
}

fn errorOf(r: Result(Int, Int)) -> Int {
  match r {
    Ok(_) -> 0
    Err(e) -> e
  }
}
",
        // `?` inside a callback returns from the callback.
        "\
pub fn main(system: System) -> Unit {
  let console = system.console()
  let found = [1, 2, 3].map(half)
  console.print(found.map(fn(o) { o.withDefault(-1).toString() }).join(\",\"))
}

fn half(x: Int) -> Option(Int) {
  let even = check(x)?
  Some(even / 2)
}

fn check(x: Int) -> Option(Int) {
  match x % 2 {
    0 -> Some(x)
    _ -> None
  }
}
",
        // A fatal error inside a callback, after some output.
        "\
pub fn main(system: System) -> Unit {
  let console = system.console()
  [2, 1, 0].each(fn(x) { console.print((10 / x).toString()) })
}
",
    ];
    // A callback of the wrong type (not returning a `Bool`, wrong number of parameters, not a
    // function) is a compile error since the type checker (decision 0018), so it cannot reach
    // either implementation.
    let native = RunOptions::default();
    let interpreted = RunOptions {
        max_callback_depth: 0,
        ..RunOptions::default()
    };
    for source in programs {
        let expected = run(source, &native);
        assert_eq!(run(source, &interpreted), expected, "{source}");
    }
    let (output, result) = run(programs[0], &interpreted);
    assert_eq!(result, Ok(()));
    assert_eq!(
        output,
        "6 2 8 2 10\n5\n4\n0\n31415\n100\n0\n4\n0\n4\n0\n4\n0\n3\n1\n4\n1\n5\n"
    );
    let (output, result) = run(programs[2], &interpreted);
    assert_eq!(output, "5\n10\n");
    let fatal = result.unwrap_err();
    assert_eq!(fatal.message, "division by zero");
    let (_, span) = fatal.location.expect("location");
    assert_eq!(&programs[2][span.range()], "10 / x");
}

#[test]
fn nested_native_callbacks_are_limited() {
    // `sort` calls its comparison natively: sorting inside the comparison nests callbacks.
    let source = "\
pub fn main(system: System) -> Unit {
  let console = system.console()
  console.print(depth(150).toString())
  console.print(depth(300).toString())
}

// The comparison sorts again, one level down (and ignores the result).
fn depth(n: Int) -> Int {
  match n {
    0 -> 0
    _ -> [n, n - 1].sort(fn(a, b) { a.compare(b + depth(n - 1) * 0) }).length()
  }
}
";
    assert_eq!(inflexible_eval::MAX_CALLBACK_DEPTH, 200);
    // Each nested callback takes up to about 15 KB of native stack in debug builds.
    let (output, result) = std::thread::Builder::new()
        .stack_size(16 * 1024 * 1024)
        .spawn(move || run(source, &RunOptions::default()))
        .expect("thread")
        .join()
        .expect("no crash");
    assert_eq!(output, "2\n");
    let fatal = result.unwrap_err();
    assert_eq!(fatal.message, "stack overflow");
    assert!(!fatal.internal);
    let (_, span) = fatal.location.expect("location");
    assert!(source[span.range()].starts_with("[n, n - 1].sort("));
}

#[test]
fn pairs_zip_indexed_take_while_drop_while_and_padding() {
    let source = "\
import date
import int
import pair

pub fn main(system: System) -> Unit {
  let console = system.console()
  let names = [\"Ana\", \"Bruno\", \"Carla\"]
  let scores = [7, 12, 103, 99]
  names.zip(scores).map(row).each(fn(line) { console.print(line) })
  names.indexed().each(fn(p) { console.print(\"{p.first.toString()}: {p.second}\") })
  let limit = 50
  console.print(show(scores.takeWhile(fn(n) { n < limit })))
  console.print(show(scores.dropWhile(fn(n) { n < limit })))
  console.print(show(scores.takeWhile(fn(n) { n > limit })))
  console.print(show(scores.dropWhile(fn(n) { n > 0 })))
  console.print(\"{names.zip([]).length().toString()} {[].indexed().length().toString()}\")
  console.print(describe(pair::new(\"x\", 1)))
  console.print(\"[{\"ab\".padStart(7, \"-=\")}] [{\"ab\".padEnd(1, \"-\")}] [{\"ab\".padEnd(4, \"\")}]\")
  match date::new(2026, 12, 31) {
    Ok(d) -> console.print(d.weekday().toString())
    Err(reason) -> console.print(reason)
  }
}

fn show(xs: List(Int)) -> String {
  \"[{xs.map(int::toString).join(\", \")}]\"
}

fn row(p: Pair(String, Int)) -> String {
  \"{p.first.padEnd(6, \".\")}{p.second.toString().padStart(4, \" \")}\"
}

fn describe(p: Pair(String, Int)) -> String {
  match p {
    pair::Pair(first: f, second: s) -> \"{f} and {s.toString()}\"
  }
}
";
    let (output, result) = run(source, &RunOptions::default());
    assert_eq!(result, Ok(()));
    assert_eq!(
        output,
        "\
Ana...   7
Bruno.  12
Carla. 103
0: Ana
1: Bruno
2: Carla
[7, 12]
[103, 99]
[]
[]
0 0
x and 1
[-=-=-ab] [ab] [ab]
Thursday
"
    );
}

#[test]
fn errors_inside_take_while_point_at_the_lambda() {
    let source = "\
pub fn main(system: System) -> Unit {
  let console = system.console()
  let xs = [1, 0].takeWhile(fn(x) { 10 / x > 0 })
  console.print(xs.length().toString())
}
";
    let (_, result) = run(source, &RunOptions::default());
    let fatal = result.unwrap_err();
    assert_eq!(fatal.message, "division by zero");
    let (_, span) = fatal.location.expect("location");
    assert_eq!(&source[span.range()], "10 / x");
}
