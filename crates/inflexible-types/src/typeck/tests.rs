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
pub fn identity(x: T) -> T {
  x
}

pub fn both() -> String {
  let n = identity(1) + 1
  identity(n.toString())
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
pub fn f(xs: List(Int), text: String, o: Option(Int)) -> Int {
  let sorted = xs.sort(fn(a, b) { b.compare(a) })
  let parsed = text.trim().toInt().toOption().withDefault(0)
  let first = sorted.at(0).withDefault(o.withDefault(parsed))
  match first.compare(parsed) {
    Less -> first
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
    let errors = check_files(&[
        ("shape.ifx", "pub type Shape {\n  Shape(side: Int)\n}\n"),
        ("main.ifx", "pub fn f(s: Shape) -> Int {\n  s.side\n}\n"),
    ]);
    assert_eq!(
        errors,
        ["main.ifx:1: type `Shape` belongs to module `shape`, which is not imported"]
    );
}

#[test]
fn stdlib_types_need_no_import() {
    accepts(
        "\
pub fn f(d: Date, j: Json, o: Order) -> String {
  match o {
    Less -> d.toString()
    _ -> json::serialize(j)
  }
}
",
    );
}

#[test]
fn dict_and_set_are_built_in_types() {
    accepts(
        "\
pub fn f(d: Dict(String, Int), s: Set(Int)) -> Int {
  let more = d.insert(\"b\", 2)
  let all = dict::fromList([entry::Entry(key: \"a\", value: 1)])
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
pub fn rows(names: List(String), scores: List(Int)) -> List(String) {
  names.zip(scores).map(fn(p) { \"{p.first.padEnd(8, \".\")}{p.second.toString().padStart(4, \" \")}\" })
}

pub fn numbered(people: List(String)) -> List(String) {
  people.indexed().map(fn(p) { \"{p.first + 1}. {p.second}\" })
}

pub fn split(xs: List(Int)) -> Pair(List(Int), List(Int)) {
  pair::Pair(first: xs.takeWhile(fn(x) { x < 3 }), second: xs.dropWhile(fn(x) { x < 3 }))
}

pub fn swap(p: Pair(A, B)) -> Pair(B, A) {
  match p {
    Pair(first: a, second: b) -> pair::Pair(first: b, second: a)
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
fn pairs_are_built_with_their_public_constructor() {
    // `Pair` has a `pub` constructor (decision 0029); `Date` checks its values and keeps its
    // constructor private.
    accepts(
        "\
pub fn f() -> Pair(Int, Int) {
  pair::Pair(first: 1, second: 2)
}
",
    );
    rejects(
        "\
pub fn f() -> Date {
  date::Date(year: 2000, month: 13, day: 1)
}
",
        "values of type `Date` can only be constructed inside module `date`",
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

// ----- Json, Resource and decoding (decision 0024) --------------------------------------------

/// Checks the `.ifx` files of a project that may also hold resources.
fn check_project(files: &[(&str, &str)]) -> Vec<String> {
    let sources: BTreeMap<String, String> = files
        .iter()
        .map(|(path, text)| (path.to_string(), text.to_string()))
        .collect();
    let roots: Vec<&str> = sources
        .keys()
        .map(String::as_str)
        .filter(|path| path.ends_with(".ifx"))
        .collect();
    render(&check(&roots, &sources))
}

fn project_accepts(files: &[(&str, &str)]) {
    let errors = check_project(files);
    assert!(errors.is_empty(), "unexpected errors: {errors:#?}");
}

fn project_rejects(files: &[(&str, &str)], expected: &str) {
    let errors = check_project(files);
    assert!(
        errors.iter().any(|e| e.contains(expected)),
        "expected an error containing {expected:?}, got {errors:#?}"
    );
}

const USER_FROM_JSON: &str = "\
pub type User {
  User(name: String, age: Int)
}

pub fn fromJson(j: Json) -> Result(User, String) {
  j.decode()
}
";

#[test]
fn decode_builds_the_type_of_its_own_module() {
    project_accepts(&[("user.ifx", USER_FROM_JSON)]);
    project_accepts(&[(
        "user.ifx",
        "\
pub type User {
  User(name: String, age: Int)
}

pub fn listFromJson(j: Json) -> Result(List(User), String) {
  j.decode()
}

pub fn fromJson(j: Json) -> Result(User, String) {
  let user = j.decode()?
  match user.age < 0 {
    True -> Err(\"age cannot be negative\")
    False -> Ok(user)
  }
}
",
    )]);
}

#[test]
fn decode_needs_a_type_it_can_infer() {
    project_rejects(
        &[(
            "main.ifx",
            "\
pub fn main(console: Console) -> Unit {
  console.print(\"\")
  match json::parse(\"1\")?.decode() {
    Ok(_) -> Unit
    Err(_) -> Unit
  }
}
",
        )],
        "cannot infer the type that `json::decode` reads",
    );
}

#[test]
fn decode_only_builds_the_type_of_its_module() {
    project_rejects(
        &[
            ("user.ifx", USER_FROM_JSON),
            (
                "main.ifx",
                "\
import user

pub fn load(j: Json) -> Result(User, String) {
  j.decode()
}
",
            ),
        ],
        "`decode` can only build the type of the module it is written in",
    );
}

#[test]
fn nested_types_of_other_modules_need_their_conversion() {
    let address = "\
pub type Address {
  Address(city: String)
}
";
    let user = "\
import address

pub type User {
  User(name: String, address: Address)
}

pub fn fromJson(j: Json) -> Result(User, String) {
  j.decode()
}
";
    project_rejects(
        &[("address.ifx", address), ("user.ifx", user)],
        "`Address` is read by `address::fromJson`, but module `address` has no `fromJson`",
    );
    let with_conversion = "\
pub type Address {
  Address(city: String)
}

pub fn fromJson(j: Json) -> Result(Address, String) {
  j.decode()
}
";
    project_accepts(&[("address.ifx", with_conversion), ("user.ifx", user)]);
    // It must be `pub`.
    let private = with_conversion.replace("pub fn fromJson", "fn fromJson");
    project_rejects(
        &[("address.ifx", &private), ("user.ifx", user)],
        "`fromJson` is not `pub`",
    );
    // And a `Resource` is read by `fromResource`, not by `fromJson`.
    let from_resource = user
        .replace("j.decode()", "r.decode()")
        .replace("fromJson(j: Json)", "fromResource(r: Resource)")
        .replace("(j)", "(r)");
    project_rejects(
        &[
            ("address.ifx", with_conversion),
            ("user.ifx", &from_resource),
        ],
        "`Address` is read by `address::fromResource`",
    );
}

#[test]
fn types_that_hold_functions_are_not_data() {
    project_rejects(
        &[(
            "task.ifx",
            "\
pub type Task {
  Task(name: String, run: fn(Int) -> Int)
}

pub fn fromJson(j: Json) -> Result(Task, String) {
  j.decode()
}
",
        )],
        "`Task` is not data",
    );
    project_rejects(
        &[(
            "main.ifx",
            "\
pub fn main() -> Unit {
  let text = json::serialize(fn(n) { n + 1 })
  main()
}
",
        )],
        "is not data",
    );
}

#[test]
fn types_without_a_data_form_are_not_data() {
    for (ty, value) in [
        ("Set(Int)", "set::empty()"),
        ("Duration", "duration::seconds(1)"),
        ("Dict(Int, Int)", "dict::empty()"),
        ("Result(Int, String)", "Ok(1)"),
    ] {
        let source = format!(
            "pub fn show() -> String {{\n  json::serialize(make())\n}}\n\nfn make() -> {ty} {{\n  {value}\n}}\n"
        );
        project_rejects(&[("main.ifx", &source)], "is not data");
    }
}

#[test]
fn serialize_takes_data() {
    project_accepts(&[(
        "main.ifx",
        "\
pub fn show(xs: List(Option(Int)), names: Dict(String, Float)) -> String {
  \"{json::serialize(xs)}{json::serialize(names)}\"
}
",
    )]);
}

#[test]
fn a_type_that_holds_itself_with_larger_arguments_is_not_data() {
    // The check followed `Loop(Int)`, `Loop(List(Int))`, `Loop(List(List(Int)))`... forever,
    // so `inflexible check` never finished.
    let source = "\
pub type Loop(T) {
  Loop(next: Loop(List(T)), value: T)
  End
}

pub fn show() -> String {
  json::serialize(make(1))
}

pub fn fromJson(j: Json) -> Result(Loop(Int), String) {
  j.decode()
}

fn make(x: T) -> Loop(T) {
  Loop(next: End, value: x)
}
";
    let errors = check_project(&[("loop.ifx", source)]);
    assert_eq!(errors.len(), 2, "{errors:#?}");
    for error in &errors {
        assert!(error.contains("`Loop(Int)` is not data"), "{error}");
    }
    // A regular recursive type, even one that swaps its arguments, is still data.
    project_accepts(&[(
        "swap.ifx",
        "\
pub type Swap(A, B) {
  Swap(next: Swap(B, A), first: A)
  Stop
}

pub fn show(s: Swap(Int, String)) -> String {
  json::serialize(s)
}
",
    )]);
}

#[test]
fn serialize_and_decode_reject_type_variables() {
    project_rejects(
        &[(
            "main.ifx",
            "\
pub fn show(x: T) -> String {
  json::serialize(x)
}
",
        )],
        "is not data",
    );
}

#[test]
fn decode_is_a_method_and_the_module_form_is_an_error() {
    let old_form = USER_FROM_JSON.replace("j.decode()", "json::decode(j)");
    let errors = check_project(&[("user.ifx", &old_form)]);
    assert!(
        errors
            .iter()
            .any(|e| e.contains("`json::decode` is a method: call it on its first argument")),
        "got {errors:#?}"
    );
    let resource = "\
pub type User {
  User(name: String)
}

pub fn fromResource(r: Resource) -> Result(User, String) {
  resource::decode(r)
}
";
    let errors = check_project(&[("user.ifx", resource)]);
    assert!(
        errors
            .iter()
            .any(|e| e.contains("`resource::decode` is a method")),
        "got {errors:#?}"
    );
}

#[test]
fn decode_must_be_called() {
    project_rejects(
        &[(
            "user.ifx",
            "\
pub type User {
  User(name: String)
}

pub fn fromJson(j: Json) -> Result(User, String) {
  let read = json::decode
  read(j)
}
",
        )],
        "must be called where it is named",
    );
}

#[test]
fn conversions_from_documents_follow_the_conversion_rule() {
    project_rejects(
        &[(
            "user.ifx",
            "\
pub type User {
  User(name: String)
}

pub fn fromJson(text: String) -> Result(User, String) {
  Ok(User(name: text))
}
",
        )],
        "`fromJson` is a conversion from `Json`, so it takes one `Json`",
    );
}

#[test]
fn documents_are_read_with_methods() {
    project_accepts(&[(
        "main.ifx",
        "\
pub fn port(j: Json) -> Result(Int, String) {
  let server = j.field(\"server\")?
  server.field(\"port\")?.toInt()
}

pub fn first(j: Json) -> Result(String, String) {
  j.at(0)?.toString()
}
",
    )]);
    // The methods cannot be called with the prefix, and a document is not built by hand.
    project_rejects(
        &[(
            "main.ifx",
            "\
pub fn make() -> Json {
  json::Null
}
",
        )],
        "can only be constructed inside module `json`",
    );
}

#[test]
fn resource_load_reads_a_file_of_the_resources_folder() {
    let main = "\
pub fn config() -> Resource {
  resource::load(\"config.yaml\")
}
";
    project_accepts(&[
        ("main.ifx", main),
        ("resources/config.yaml", "name: demo\n"),
    ]);
    project_rejects(&[("main.ifx", main)], "resource `config.yaml` not found");
    project_rejects(
        &[("main.ifx", main), ("resources/config.yaml", "name: [x\n")],
        "`resources/config.yaml` is not valid YAML",
    );
    // The error inside the YAML is reported against the YAML file.
    project_rejects(
        &[
            ("main.ifx", main),
            ("resources/config.yaml", "a: 1\na: 2\n"),
        ],
        "resources/config.yaml:2: duplicate key `a`",
    );
}

#[test]
fn resource_load_takes_a_literal_path_inside_resources() {
    let call = |argument: &str| {
        let params = if argument.contains("path") {
            "path: String"
        } else {
            ""
        };
        format!("pub fn config({params}) -> Resource {{\n  resource::load({argument})\n}}\n")
    };
    project_rejects(
        &[("main.ifx", &call("path"))],
        "`resource::load` takes a string literal",
    );
    project_rejects(
        &[("main.ifx", &call("\"{path}.yaml\""))],
        "`resource::load` takes a string literal",
    );
    for bad in [
        "../secret.yaml",
        "/etc/x.yaml",
        "config.json",
        "a//b.yaml",
        "a\\\\b.yaml",
    ] {
        project_rejects(
            &[("main.ifx", &call(&format!("\"{bad}\"")))],
            "is not a resource path",
        );
    }
    project_accepts(&[
        ("main.ifx", &call("\"texts/welcome.yaml\"")),
        ("resources/texts/welcome.yaml", "title: Welcome\n"),
    ]);
}

// ----- Stdlib without imports, constructors in patterns without prefix (decision 0028) --------

const SHAPE: &str = "\
pub type Shape {
  Circle(radius: Int)
  Rect(width: Int, height: Int)
}

pub fn circle(diameter: Int) -> Shape {
  Circle(radius: diameter / 2)
}
";

#[test]
fn stdlib_modules_need_no_import() {
    let errors = check_files(&[
        (
            "main.ifx",
            "\
pub fn main(console: Console) -> Unit {
  console.print(list::range(0, 3).length().toString())
  console.print(float::pi.toString())
  match json::parse(\"[1]\") {
    Ok(List(items: xs)) -> console.print(xs.length().toString())
    _ -> console.print(\"not a list\")
  }
}
",
        ),
        (
            "tests/mainTest.ifx",
            "pub fn counts() -> Result(Unit, String) {\n  test::equal(list::range(0, 3).length(), 3)\n}\n",
        ),
    ]);
    assert!(errors.is_empty(), "unexpected errors: {errors:#?}");
}

#[test]
fn importing_a_stdlib_module_is_an_error() {
    rejects(
        "import list\n\npub fn count() -> Int {\n  list::range(0, 2).length()\n}\n",
        "the stdlib module `list` needs no import",
    );
}

#[test]
fn constructors_in_patterns_come_from_the_matched_type() {
    let errors = check_files(&[
        ("shape.ifx", SHAPE),
        (
            "main.ifx",
            "\
import shape

pub fn first(shapes: List(Shape)) -> Int {
  match shapes.at(0) {
    Some(Circle(radius: r)) -> r
    Some(Rect(width: w, height: _)) -> w
    None -> 0
  }
}

pub fn made(result: Result(Shape, String)) -> Int {
  match result {
    Ok(Circle(radius: r)) -> r
    Ok(Rect(width: _, height: h)) -> h
    Err(_) -> first([shape::circle(0)])
  }
}
",
        ),
    ]);
    assert!(errors.is_empty(), "unexpected errors: {errors:#?}");
}

#[test]
fn a_prefix_on_a_constructor_in_a_pattern_is_an_error() {
    let errors = check_files(&[
        ("shape.ifx", SHAPE),
        (
            "main.ifx",
            "\
import shape

pub fn round(s: Shape) -> Bool {
  match s {
    shape::Circle(radius: _) -> True
    Rect(width: _, height: _) -> False
  }
}
",
        ),
    ]);
    assert_eq!(
        errors,
        ["main.ifx:5: a constructor in a pattern takes no module prefix"]
    );
}

#[test]
fn a_constructor_of_another_type_is_an_error() {
    let errors = check_files(&[
        ("shape.ifx", SHAPE),
        (
            "main.ifx",
            "\
import shape

pub fn name(o: Option(Shape)) -> String {
  match o {
    Some(Less) -> \"less\"
    _ -> \"other\"
  }
}
",
        ),
    ]);
    assert_eq!(errors, ["main.ifx:5: `Shape` has no constructor `Less`"]);
}

#[test]
fn missing_cases_are_written_without_a_prefix() {
    let errors = check_files(&[
        ("shape.ifx", SHAPE),
        (
            "main.ifx",
            "\
import shape

pub fn round(s: Shape) -> Bool {
  match s {
    Circle(radius: _) -> True
  }
}
",
        ),
    ]);
    assert_eq!(
        errors,
        ["main.ifx:4: this `match` does not cover `Rect(width: _, height: _)`"]
    );
}

#[test]
fn a_module_imported_only_for_patterns_is_unused() {
    let errors = check_files(&[
        ("shape.ifx", SHAPE),
        (
            "factory.ifx",
            "import shape\n\npub fn make() -> Shape {\n  shape::circle(1)\n}\n",
        ),
        (
            "main.ifx",
            "\
import factory
import shape

pub fn round() -> Bool {
  match factory::make() {
    Circle(radius: _) -> True
    Rect(width: _, height: _) -> False
  }
}
",
        ),
    ]);
    assert_eq!(errors, ["main.ifx:2: `shape` is imported but never used"]);
}

#[test]
fn a_pattern_waits_for_the_type_of_a_lambda_parameter() {
    accepts(
        "\
pub type Main {
  Main(radius: Int)
}

pub fn sizeOf(m: Main) -> Int {
  let get = fn(x) {
    match x {
      Main(radius: r) -> r + 1
    }
  }
  get(m)
}
",
    );
}

#[test]
fn a_record_constructor_has_the_name_of_its_type() {
    rejects(
        "\
pub type Shape {
  Circle(radius: Float)
}
",
        "the only constructor of `Shape` is named `Circle`",
    );
    accepts(
        "\
pub type Shape {
  Circle(radius: Float)
  Square(side: Float)
}
",
    );
}

#[test]
fn functions_the_compiler_resolves_cannot_be_values() {
    let regex = "\
pub fn all() -> List(Regex) {
  [\"a+\"].map(regex::pattern)
}
";
    project_rejects(
        &[("main.ifx", regex)],
        "`regex::pattern` takes a string literal that the compiler checks, so it cannot be passed as a value",
    );
    let resource = "\
pub fn all() -> List(Resource) {
  [\"a.yaml\"].map(resource::load)
}
";
    project_rejects(
        &[("main.ifx", resource), ("resources/a.yaml", "a: 1\n")],
        "`resource::load` reads a file of `resources/` that the compiler embeds, so it cannot be passed as a value",
    );
    let bound = "\
pub fn build() -> Regex {
  let make = regex::pattern
  make(\"a+\")
}
";
    project_rejects(&[("main.ifx", bound)], "cannot be passed as a value");
    // A call with a literal is the one way.
    project_accepts(&[(
        "main.ifx",
        "pub fn build() -> Regex {\n  regex::pattern(\"a+\")\n}\n",
    )]);
}

#[test]
fn decode_cannot_be_a_value_in_any_form() {
    for (name, text) in [
        ("json", "json::decode"),
        ("resource", "resource::decode"),
        ("json", "j.decode"),
    ] {
        let source = format!(
            "\
pub type User {{
  User(name: String)
}}

pub fn fromJson(j: Json) -> Result(User, String) {{
  let read = {text}
  read(j)
}}
"
        );
        let errors = check_project(&[("user.ifx", &source)]);
        assert!(!errors.is_empty(), "{name}: `{text}` was accepted");
    }
}

#[test]
fn decode_passed_to_map_is_an_error_at_the_place_it_is_written() {
    for (module, param) in [("json", "Json"), ("resource", "Resource")] {
        let source = format!(
            "\
pub type User {{
  User(name: String)
}}

pub fn all(docs: List({param})) -> List(Result(User, String)) {{
  docs.map({module}::decode)
}}
"
        );
        project_rejects(
            &[("user.ifx", &source)],
            &format!("`{module}::decode` must be called where it is named"),
        );
    }
}

#[test]
fn capabilities_have_no_equality() {
    let reason = "is a capability, not a value: two capabilities cannot be compared";
    // `==` and `!=` on a capability.
    for op in ["==", "!="] {
        project_rejects(
            &[(
                "main.ifx",
                &format!("pub fn same(a: Console, b: Console) -> Bool {{\n  a {op} b\n}}\n"),
            )],
            &format!("a `Console` {reason}"),
        );
    }
    // Every capability, and a type that holds one (directly or inside another type).
    for capability in ["Files", "Env", "Clock", "Random", "Process", "Net"] {
        project_rejects(
            &[(
                "main.ifx",
                &format!(
                    "pub fn same(a: {capability}, b: {capability}) -> Bool {{\n  a == b\n}}\n"
                ),
            )],
            &format!("a `{capability}` {reason}"),
        );
    }
    project_rejects(
        &[(
            "main.ifx",
            "pub fn same(a: Option(Console), b: Option(Console)) -> Bool {\n  a == b\n}\n",
        )],
        "`Option(Console)` holds a capability, and a capability is not a value",
    );
    let holder = "\
pub type App {
  App(out: Console, name: String)
}
";
    let wrapper = "\
import app

pub type Wrapper {
  Wrapper(app: App)
}

pub fn same(a: Wrapper, b: Wrapper) -> Bool {
  a == b
}
";
    project_rejects(
        &[("app.ifx", holder), ("wrapper.ifx", wrapper)],
        "`Wrapper` holds a capability, and a capability is not a value",
    );
    // The comparable constraint of the stdlib functions and of generic project functions.
    for (call, function) in [
        ("xs.has(console)", "list::has"),
        (
            "dict::fromList([entry::Entry(key: console, value: 1)]).length() == 1",
            "dict::fromList",
        ),
        ("set::fromList(xs).length() == 1", "set::fromList"),
    ] {
        project_rejects(
            &[(
                "main.ifx",
                &format!(
                    "pub fn check(console: Console) -> Bool {{\n  let xs = [console]\n  {call}\n}}\n"
                ),
            )],
            &format!("`{function}` compares its"),
        );
    }
    project_rejects(
        &[(
            "main.ifx",
            "\
pub fn same(a: T, b: T) -> Bool {
  a == b
}

pub fn use(console: Console) -> Bool {
  same(console, console)
}
",
        )],
        "`same` compares its `T` values, but here `T` is `Console`",
    );
    // `test::equal` on two fakes does not leak the fake.
    project_rejects(
        &[
            (
                "main.ifx",
                "pub fn main(console: Console) -> Unit {\n  console.print(\"x\")\n}\n",
            ),
            (
                "tests/mainTest.ifx",
                "\
pub fn same() -> Result(Unit, String) {
  let a = test::console([])
  let b = test::console([])
  test::equal(a, b)
}
",
            ),
        ],
        "`test::equal` compares its `T` values, but here `T` is `Console`",
    );
    // Data is still comparable, including types with no capability.
    project_accepts(&[(
        "main.ifx",
        "pub fn same(a: Option(Int), b: List(String)) -> Bool {\n  a == Some(1) and b == [\"x\"]\n}\n",
    )]);
}
