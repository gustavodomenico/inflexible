//! Method calls (decision 0015): `value.name(...)` calls the function `name` of the module of
//! the value's type, and is the only way to call a function that takes that type first.

use std::collections::BTreeMap;

use inflexible_eval::{BufferedHost, Fatal, FileErrors, RunOptions, Value, call_function, load};

fn project(files: &[(&str, &str)]) -> BTreeMap<String, String> {
    files
        .iter()
        .map(|(path, text)| (path.to_string(), text.to_string()))
        .collect()
}

fn render(errors: &[FileErrors]) -> Vec<String> {
    errors
        .iter()
        .flat_map(|file| {
            file.diagnostics.iter().map(move |d| {
                let help = d.help.as_deref().unwrap_or("");
                format!("{}: {} | {help}", file.source.name(), d.message)
            })
        })
        .collect()
}

/// Calls the zero-argument function `name` of the entry module `main.ifx`.
fn call(files: &[(&str, &str)], name: &str) -> Result<Value, Fatal> {
    let program = load("main.ifx", &project(files))
        .unwrap_or_else(|errors| panic!("unexpected errors: {:#?}", render(&errors)));
    let mut host = BufferedHost::default();
    call_function(
        &program,
        "main",
        name,
        Vec::new(),
        &mut host,
        &RunOptions::default(),
    )
}

fn value(files: &[(&str, &str)], name: &str) -> Value {
    call(files, name).unwrap_or_else(|fatal| panic!("unexpected fatal error: {fatal:?}"))
}

fn errors(files: &[(&str, &str)]) -> Vec<String> {
    match load("main.ifx", &project(files)) {
        Ok(_) => panic!("expected errors"),
        Err(errors) => render(&errors),
    }
}

fn assert_error(errors: &[String], expected: &str) {
    assert!(
        errors.iter().any(|e| e.contains(expected)),
        "expected an error containing {expected:?}, got {errors:#?}"
    );
}

fn string(text: &str) -> Value {
    Value::string(text)
}

const CIRCLE: &str = "\
pub type Circle {
  Circle(radius: Int)
}

pub fn new(radius: Int) -> Circle {
  Circle(radius: radius)
}

pub fn describe(c: Circle) -> String {
  \"circle {c.radius.toString()}\"
}

pub fn scaled(c: Circle, factor: Int) -> Circle {
  Circle(radius: c.radius * factor)
}
";

const SQUARE: &str = "\
import circle

pub type Square {
  Square(side: Int)
}

pub fn new(side: Int) -> Square {
  Square(side: side)
}

pub fn describe(s: Square) -> String {
  \"square {s.side.toString()}\"
}

pub fn inscribed(s: Square) -> Circle {
  circle::new(s.side / 2)
}
";

#[test]
fn methods_dispatch_on_the_type_of_the_receiver() {
    let main = "\
import circle
import square

pub fn names() -> List(String) {
  [circle::new(1).describe(), square::new(2).describe(), circle::new(1).scaled(3).describe()]
}
";
    let files = [
        ("main.ifx", main),
        ("circle.ifx", CIRCLE),
        ("square.ifx", SQUARE),
    ];
    let expected = Value::List(
        [string("circle 1"), string("square 2"), string("circle 3")]
            .into_iter()
            .collect(),
    );
    assert_eq!(value(&files, "names"), expected);
}

#[test]
fn method_calls_need_no_import() {
    // `main` never imports `circle`, yet calls a method of a `Circle` it got from `square`.
    let main = "\
import square

pub fn name() -> String {
  square::new(8).inscribed().describe()
}

pub fn parsed() -> Result(Int, String) {
  \"12\".toInt()
}
";
    let files = [
        ("main.ifx", main),
        ("circle.ifx", CIRCLE),
        ("square.ifx", SQUARE),
    ];
    assert_eq!(value(&files, "name"), string("circle 4"));
    assert_eq!(value(&files, "parsed"), Value::ok(Value::int(12)));
}

#[test]
fn stdlib_values_have_methods() {
    let main = "\
import int
import set

pub fn texts() -> List(String) {
  [
    5.toString(),
    1.5.toString(),
    \"a,b,c\".split(\",\").reverse().join(\"-\"),
    [3, 1, 2].sort(int::compare).map(int::toString).join(\"\"),
    Some(2).map(fn(x) { x * 10 }).withDefault(0).toString(),
    (1 + 2).max(-7.absolute()).toString(),
  ]
}

pub fn checks() -> List(Bool) {
  [Err(\"no\").isOk(), set::fromList([1, 2]).has(2), [].isEmpty()]
}
";
    let expected = Value::List(
        [
            string("5"),
            string("1.5"),
            string("c-b-a"),
            string("123"),
            string("20"),
            string("3"),
        ]
        .into_iter()
        .collect(),
    );
    let files = [("main.ifx", main)];
    assert_eq!(value(&files, "texts"), expected);
    let checks = [Value::bool(false), Value::bool(true), Value::bool(true)];
    assert_eq!(
        value(&files, "checks"),
        Value::List(checks.into_iter().collect())
    );
}

#[test]
fn a_function_in_a_field_is_called_like_a_method() {
    let counter = "\
pub type Counter {
  Counter(step: fn(Int) -> Int, start: Int)
}

pub fn new(step: fn(Int) -> Int, start: Int) -> Counter {
  Counter(step: step, start: start)
}
";
    let main = "\
import counter

pub fn next() -> Int {
  let c = counter::new(fn(n) { n + 2 }, 1)
  c.step(c.start)
}
";
    assert_eq!(
        value(&[("main.ifx", main), ("counter.ifx", counter)], "next"),
        Value::int(3)
    );
}

#[test]
fn methods_cannot_be_called_as_functions() {
    let main = "\
import circle
import list

pub fn main(system: System) -> Unit {
  let a = list::length([1, 2])
  let b = circle::describe(circle::new(1))
  let c = list::map([1], fn(x) { x })
  system.console().print(\"\")
}
";
    let errors = errors(&[("main.ifx", main), ("circle.ifx", CIRCLE)]);
    assert_error(
        &errors,
        "main.ifx: `list::length` is a method: call it on its first argument | write `[1, 2].length()`",
    );
    assert_error(
        &errors,
        "`circle::describe` is a method: call it on its first argument | write `circle::new(1).describe()`",
    );
    assert_error(&errors, "| write `[1].map(fn(x) { x })`");
}

#[test]
fn methods_of_the_own_module_are_called_as_methods_too() {
    let circle = "\
pub type Circle {
  Circle(radius: Int)
}

pub fn double(c: Circle) -> Circle {
  grow(c, 2)
}

fn grow(c: Circle, factor: Int) -> Circle {
  Circle(radius: c.radius * factor)
}
";
    let errors = errors(&[("main.ifx", "import circle\n"), ("circle.ifx", circle)]);
    assert_error(
        &errors,
        "circle.ifx: `grow` is a method: call it on its first argument | write `c.grow(2)`",
    );
}

#[test]
fn methods_can_be_passed_as_values_with_the_prefix() {
    let main = "\
import int

pub fn texts() -> List(String) {
  [1, 2].map(int::toString)
}
";
    let expected = Value::List([string("1"), string("2")].into_iter().collect());
    assert_eq!(value(&[("main.ifx", main)], "texts"), expected);
}

#[test]
fn unknown_methods_are_compile_errors() {
    let main = "\
pub fn main(system: System) -> Unit {
  let a = [1].lenght()
  let b = \"x\".print()
  let c = \"x\".range()
  system.console().print(\"\")
}
";
    let errors = errors(&[("main.ifx", main)]);
    assert_error(
        &errors,
        "main.ifx: `List(Int)` has no method `lenght` | did you mean `length`?",
    );
    assert_error(
        &errors,
        "`String` has no method `print` | `print` is a method of `Console`",
    );
    assert_error(
        &errors,
        "`String` has no method `range` | `list::range` does not take a receiver: write `list::range(...)`",
    );
}

#[test]
fn private_methods_are_visible_only_in_their_module() {
    let circle = "\
pub type Circle {
  Circle(radius: Int)
}

pub fn new(radius: Int) -> Circle {
  Circle(radius: radius)
}

fn secret(c: Circle) -> Int {
  c.radius
}
";
    let main = "\
import circle

pub fn main(system: System) -> Unit {
  system.console().print(circle::new(1).secret().toString())
}
";
    let errors = errors(&[("main.ifx", main), ("circle.ifx", circle)]);
    assert_error(
        &errors,
        "main.ifx: method `secret` is private to module `circle` | mark it `pub` in `circle.ifx`",
    );
}

#[test]
fn a_private_method_is_found_from_the_receiver_type() {
    // Another module has a public `describe`, but the call is resolved from the receiver's
    // type, whose own `describe` is private.
    let hidden = "\
pub type Hidden {
  Hidden(n: Int)
}

pub fn new() -> Hidden {
  Hidden(n: 1)
}

fn describe(h: Hidden) -> String {
  \"hidden\"
}
";
    let main = "\
import circle
import hidden

pub fn name() -> String {
  hidden::new().describe()
}
";
    let files = [
        ("main.ifx", main),
        ("circle.ifx", CIRCLE),
        ("hidden.ifx", hidden),
    ];
    let errors = errors(&files);
    assert_error(
        &errors,
        "main.ifx: method `describe` is private to module `hidden` | mark it `pub` in `hidden.ifx`",
    );
}

#[test]
fn a_method_missing_for_the_receiver_type_is_a_compile_error() {
    let main = "\
pub fn name() -> String {
  True.toString()
}

pub fn count() -> Int {
  [1].length(2)
}
";
    let errors = errors(&[("main.ifx", main)]);
    assert_error(&errors, "main.ifx: `Bool` has no method `toString` | ");
    assert_error(
        &errors,
        "main.ifx: `list::length` takes no arguments, but 1 was given",
    );
}

#[test]
fn a_method_cannot_share_a_name_with_a_field() {
    let circle = "\
pub type Circle {
  Circle(radius: Int)
}

pub fn radius(c: Circle) -> Int {
  1
}
";
    let errors = errors(&[("main.ifx", "import circle\n"), ("circle.ifx", circle)]);
    assert_error(
        &errors,
        "circle.ifx: method `radius` has the same name as a field of `Circle`",
    );
}

#[test]
fn type_names_are_unique_in_a_program() {
    let errors = errors(&[
        ("main.ifx", "import a\nimport b\n"),
        ("a.ifx", "pub type Thing {\n  Thing\n}\n"),
        ("b.ifx", "pub type Thing {\n  Other\n}\n"),
    ]);
    assert_error(
        &errors,
        "b.ifx: type `Thing` is also declared in module `a`",
    );

    let errors = errors_for_entry("type Order {\n  Order(id: Int)\n}\n");
    assert_error(
        &errors,
        "type `Order` already exists in the standard library",
    );
}

fn errors_for_entry(source: &str) -> Vec<String> {
    errors(&[("main.ifx", source)])
}

#[test]
fn a_field_access_in_parentheses_is_not_called() {
    let main = "\
type Counter {
  Counter(step: fn(Int) -> Int)
}

pub fn next(c: Counter) -> Int {
  (c.step)(1)
}
";
    let errors = errors(&[("main.ifx", main)]);
    assert_error(
        &errors,
        "a function stored in a field is called like a method | write `c.step(1)`",
    );
}
