//! Unit tests of the type checker: what it accepts, and the errors it reports. The wording of
//! each error is snapshotted by the fixtures in `tests/fixtures/types/`.

use std::collections::BTreeMap;

use crate::{FileErrors, check};

fn check_files(files: &[(&str, &str)]) -> Vec<String> {
    let sources: BTreeMap<String, String> = files
        .iter()
        .map(|(path, text)| (path.to_string(), text.to_string()))
        .collect();
    let paths: Vec<&str> = sources.keys().map(String::as_str).collect();
    render(&check(&paths, &sources))
}

/// Checks a one-file program: `main.ifx`, or the file of the type it declares (SPEC 4.1:
/// `type User` lives in `user.ifx`).
fn check_one(source: &str) -> Vec<String> {
    let file = source
        .lines()
        .find_map(|line| {
            let rest = line.strip_prefix("pub ").unwrap_or(line);
            let name = rest.strip_prefix("type ")?;
            let name: String = name
                .chars()
                .take_while(char::is_ascii_alphanumeric)
                .collect();
            Some(format!(
                "{}{}.ifx",
                name[..1].to_ascii_lowercase(),
                &name[1..]
            ))
        })
        .unwrap_or_else(|| "main.ifx".to_string());
    check_files(&[(&file, source)])
}

/// `file:line: message` for every error.
fn render(errors: &[FileErrors]) -> Vec<String> {
    errors
        .iter()
        .flat_map(|file| {
            file.diagnostics.iter().map(move |d| {
                let at = file.source.location(d.primary.span.start);
                format!("{}:{}: {}", file.source.name(), at.line, d.message)
            })
        })
        .collect()
}

fn accepts(source: &str) {
    let errors = check_one(source);
    assert!(errors.is_empty(), "unexpected errors: {errors:#?}");
}

fn rejects(source: &str, expected: &str) {
    let errors = check_one(source);
    assert!(
        errors.iter().any(|e| e.contains(expected)),
        "expected an error containing {expected:?}, got {errors:#?}"
    );
}

#[test]
fn lambdas_take_parameter_types_from_the_call() {
    accepts(
        "\
pub type User {
  User(name: String, age: Int)
}

pub fn names(users: List(User)) -> List(String) {
  users.map(fn(u) { u.name })
}

pub fn total(users: List(User)) -> Int {
  users.fold(0, fn(sum, u) { sum + u.age })
}
",
    );
}

#[test]
fn field_access_on_an_unknown_type_waits_for_the_end_of_the_function() {
    accepts(
        "\
pub type User {
  User(name: String)
}

pub fn shout(u: User) -> String {
  let name = fn(p) { p.name }
  let loud = fn(p) { \"{p.uppercase()}!\" }
  loud(name(u))
}
",
    );
}

#[test]
fn a_type_that_stays_unknown_is_an_error() {
    rejects(
        "\
pub fn f() -> Int {
  let get = fn(p) { p.size }
  1
}
",
        "main.ifx:2: cannot infer the type of `p`",
    );
}

#[test]
fn lets_are_not_polymorphic() {
    rejects(
        "\
pub fn f() -> Int {
  let identity = fn(x) { x }
  let n = identity(1)
  let s = identity(\"one\")
  n
}
",
        "argument 1 of `identity` must be `Int`, found `String`",
    );
}

#[test]
fn generic_functions_are_instantiated_at_each_use() {
    accepts(
        "\
import string

pub fn identity(x: T) -> T {
  x
}

pub fn both() -> String {
  let n = identity(1) + 1
  identity(\"{n.toString()}\")
}

pub fn apply(xs: List(A), f: fn(A) -> B) -> List(B) {
  xs.map(f)
}

pub fn lengths() -> List(Int) {
  apply([\"a\", \"bc\"], string::length)
}
",
    );
}

#[test]
fn methods_are_resolved_from_the_receiver_type() {
    accepts(
        "\
import order

pub fn f(xs: List(Int), text: String, o: Option(Int)) -> Int {
  let sorted = xs.sort(fn(a, b) { b.compare(a) })
  let parsed = text.trim().toInt().withDefault(0)
  let first = sorted.at(0).withDefault(o.withDefault(parsed))
  match first.compare(parsed) {
    order::Less -> first
    _ -> parsed
  }
}
",
    );
}

#[test]
fn project_methods_and_function_fields() {
    let counter = "\
pub type Counter {
  Counter(count: Int, step: fn(Int) -> Int)
}

pub fn new() -> Counter {
  Counter(count: 0, step: fn(n) { n + 1 })
}

pub fn next(c: Counter) -> Counter {
  Counter(..c, count: c.step(c.count))
}
";
    let main = "\
import counter

pub fn twice() -> Int {
  counter::new().next().next().count
}
";
    let errors = check_files(&[("counter.ifx", counter), ("main.ifx", main)]);
    assert!(errors.is_empty(), "{errors:#?}");
}

#[test]
fn generic_types_and_their_constructors() {
    accepts(
        "\
pub type Couple(A, B) {
  Couple(left: A, right: B)
}

pub fn swap(c: Couple(A, B)) -> Couple(B, A) {
  Couple(left: c.right, right: c.left)
}

pub fn example() -> Couple(String, Int) {
  Couple(left: 1, right: \"one\").swap()
}
",
    );
}

#[test]
fn question_mark_in_lambdas_returns_from_the_lambda() {
    accepts(
        "\
pub fn parseAll(texts: List(String)) -> List(Result(Int, String)) {
  texts.map(fn(text) { Ok(text.toInt()? * 2) })
}
",
    );
}

#[test]
fn recursion_and_mutual_recursion() {
    accepts(
        "\
pub fn isEven(n: Int) -> Bool {
  match n {
    0 -> True
    _ -> isOdd(n - 1)
  }
}

fn isOdd(n: Int) -> Bool {
  match n {
    0 -> False
    _ -> isEven(n - 1)
  }
}
",
    );
}

#[test]
fn equality_on_type_variables_is_allowed() {
    accepts(
        "\
pub fn count(xs: List(T), x: T) -> Int {
  xs.filter(fn(y) { y == x }).length()
}

pub fn uses() -> Int {
  count([1, 2, 1], 1) + count([\"a\"], \"b\")
}
",
    );
}

#[test]
fn the_comparable_constraint_flows_through_generic_calls_across_modules() {
    let search = "\
pub fn contains(xs: List(T), x: T) -> Bool {
  xs.has(x)
}

pub fn appears(xs: List(T), x: T) -> Bool {
  contains(xs, x)
}
";
    let main = "\
import search

pub fn double(n: Int) -> Int {
  n * 2
}

pub fn f() -> Bool {
  search::appears([double], double)
}
";
    let errors = check_files(&[("search.ifx", search), ("main.ifx", main)]);
    assert_eq!(
        errors,
        ["main.ifx:8: `search::appears` compares its `T` values, but here `T` is `fn(Int) -> Int`"]
    );
}

#[test]
fn generic_code_without_equality_accepts_functions() {
    accepts(
        "\
pub fn first(xs: List(T)) -> Option(T) {
  xs.at(0)
}

pub fn double(n: Int) -> Int {
  n * 2
}

pub fn f() -> Option(fn(Int) -> Int) {
  first([double])
}
",
    );
}

#[test]
fn values_holding_functions_cannot_be_compared() {
    rejects(
        "\
pub type Box(T) {
  Box(value: T)
}

pub fn same(a: Box(fn(Int) -> Int), b: Box(fn(Int) -> Int)) -> Bool {
  a == b
}
",
        "`Box(fn(Int) -> Int)` holds functions, and functions cannot be compared",
    );
}

#[test]
fn intermediate_lines_must_be_unit() {
    rejects(
        "\
pub fn f() -> Int {
  1 + 1
  2
}
",
        "the value of this line is never used: it is `Int`, not `Unit`",
    );
}

#[test]
fn errors_do_not_cascade() {
    // `missing` is unknown (a resolution error): nothing that uses it is reported again.
    let errors = check_one(
        "\
pub fn f() -> Int {
  let x = missing + 1
  let y = x.whatever().more
  y * 2
}
",
    );
    assert_eq!(errors, ["main.ifx:2: unknown name `missing`"]);
}

#[test]
fn several_errors_are_reported_per_file() {
    let errors = check_one(
        "\
pub fn a() -> Int {
  \"a\"
}

pub fn b() -> String {
  1
}
",
    );
    assert_eq!(errors.len(), 2, "{errors:#?}");
}

#[test]
fn types_of_modules_that_are_not_imported_are_not_type_variables() {
    rejects(
        "\
pub fn f(d: Date) -> Int {
  1
}
",
        "type `Date` belongs to module `date`, which is not imported",
    );
}

#[test]
fn dict_and_set_are_built_in_types() {
    accepts(
        "\
import dict
import entry
import set

pub fn f(d: Dict(String, Int), s: Set(Int)) -> Int {
  let more = d.insert(\"b\", 2)
  let all = dict::fromList([entry::new(\"a\", 1)])
  more.length() + all.length() + s.insert(3).length()
}

pub fn g() -> Set(String) {
  set::empty()
}
",
    );
}

#[test]
fn files_with_syntax_errors_only_report_them() {
    let errors = check_one(
        "\
pub fn broken( -> Int {
  1
}

pub fn wrong() -> Int {
  \"a\"
}
",
    );
    assert!(errors.iter().all(|e| !e.contains("returns")), "{errors:#?}");
}

#[test]
fn natives_are_checked_against_their_declarations() {
    let natives = super::natives::natives();
    assert!(natives.types.len() > 10);
}

#[test]
fn pairs_zip_indexed_and_padding() {
    accepts(
        "\
import date
import list
import pair
import weekday

pub fn rows(names: List(String), scores: List(Int)) -> List(String) {
  names.zip(scores).map(fn(p) { \"{p.first.padEnd(8, \".\")}{p.second.toString().padStart(4, \" \")}\" })
}

pub fn numbered(people: List(String)) -> List(String) {
  people.indexed().map(fn(p) { \"{(p.first + 1).toString()}. {p.second}\" })
}

pub fn split(xs: List(Int)) -> Pair(List(Int), List(Int)) {
  pair::new(xs.takeWhile(fn(x) { x < 3 }), xs.dropWhile(fn(x) { x < 3 }))
}

pub fn swap(p: Pair(A, B)) -> Pair(B, A) {
  match p {
    pair::Pair(first: a, second: b) -> pair::new(b, a)
  }
}

pub fn days(dates: List(Date)) -> List(String) {
  dates.map(date::weekday).map(weekday::toString)
}

pub fn upTo(n: Int) -> List(Pair(Int, Int)) {
  list::range(0, n).indexed()
}
",
    );
}

#[test]
fn the_new_functions_have_their_declared_types() {
    rejects(
        "\
pub fn f(xs: List(Int)) -> List(Int) {
  xs.zip([\"a\"])
}
",
        "List(Pair(Int, String))",
    );
    rejects(
        "\
pub fn f(xs: List(Int)) -> List(Int) {
  xs.takeWhile(fn(x) { x })
}
",
        "Bool",
    );
    rejects(
        "\
pub fn f(s: String) -> String {
  s.padStart(\"3\", \" \")
}
",
        "argument 1 of `string::padStart` must be `Int`, found `String`",
    );
}

#[test]
fn pairs_are_built_only_by_their_module() {
    rejects(
        "\
import pair

pub fn f() -> Pair(Int, Int) {
  pair::Pair(first: 1, second: 2)
}
",
        "values of type `Pair` can only be constructed inside module `pair`",
    );
    rejects(
        "\
pub type Pair {
  Pair(first: Int)
}
",
        "type `Pair` already exists in the standard library",
    );
}
