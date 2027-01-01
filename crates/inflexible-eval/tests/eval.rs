//! Evaluator tests that only use the prelude (no stdlib imports), plus loading and
//! name-resolution errors.

use std::collections::BTreeMap;

use inflexible_eval::{
    Backend, BufferedHost, Fatal, FileErrors, Program, RunOptions, TreeWalker, Value,
    call_function, entry_module, load, public_functions, run_main,
};
use num_bigint::BigInt;

fn project(files: &[(&str, &str)]) -> BTreeMap<String, String> {
    files
        .iter()
        .map(|(path, text)| (path.to_string(), text.to_string()))
        .collect()
}

/// The module a one-file program is loaded as: `main`, or the module of the type it declares
/// (SPEC 4.1: `type Shape` lives in `shape.ifx`).
fn module_of(source: &str) -> String {
    source
        .lines()
        .find_map(|line| {
            let rest = line.strip_prefix("pub ").unwrap_or(line);
            let name = rest.strip_prefix("type ")?;
            let name: String = name
                .chars()
                .take_while(char::is_ascii_alphanumeric)
                .collect();
            Some(name[..1].to_ascii_lowercase() + &name[1..])
        })
        .unwrap_or_else(|| "main".to_string())
}

fn load_one(source: &str) -> Program {
    let file = format!("{}.ifx", module_of(source));
    match load(&file, &project(&[(&file, source)])) {
        Ok(program) => program,
        Err(errors) => panic!("unexpected errors: {}", render(&errors)),
    }
}

fn render(errors: &[FileErrors]) -> String {
    errors
        .iter()
        .flat_map(|file| {
            file.diagnostics
                .iter()
                .map(move |d| format!("{}: {}", file.source.name(), d.message))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn call_with(source: &str, name: &str, options: &RunOptions) -> Result<Value, Fatal> {
    let program = load_one(source);
    let mut host = BufferedHost::default();
    call_function(
        &program,
        &module_of(source),
        name,
        Vec::new(),
        &mut host,
        options,
    )
}

/// Calls the zero-argument function `name` of a one-file program.
fn call(source: &str, name: &str) -> Result<Value, Fatal> {
    call_with(source, name, &RunOptions::default())
}

fn value(source: &str, name: &str) -> Value {
    call(source, name).unwrap_or_else(|fatal| panic!("unexpected fatal error: {fatal:?}"))
}

fn int(n: i64) -> Value {
    Value::int(n)
}

/// The text covered by the location of a fatal error.
fn located_text<'a>(source: &'a str, fatal: &Fatal) -> &'a str {
    let (module, span) = fatal
        .location
        .as_ref()
        .expect("fatal errors have a location");
    assert_eq!(*module, module_of(source));
    &source[span.range()]
}

fn load_errors(files: &[(&str, &str)], entry: &str) -> Vec<String> {
    match load(entry, &project(files)) {
        Ok(_) => panic!("expected errors"),
        Err(errors) => errors
            .iter()
            .flat_map(|file| {
                file.diagnostics
                    .iter()
                    .map(move |d| format!("{}: {}", file.source.name(), d.message))
            })
            .collect(),
    }
}

fn assert_error(errors: &[String], expected: &str) {
    assert!(
        errors.iter().any(|e| e.contains(expected)),
        "expected an error containing {expected:?}, got {errors:#?}"
    );
}

// ----- Arithmetic -----------------------------------------------------------------------------

#[test]
fn int_arithmetic() {
    let source = "\
pub fn sum() -> Int {
  1 + 2 * 3 - 4
}

pub fn negative() -> Int {
  -(2 + 3)
}
";
    assert_eq!(value(source, "sum"), int(3));
    assert_eq!(value(source, "negative"), int(-5));
}

#[test]
fn ints_have_arbitrary_precision() {
    let source = "\
pub fn big() -> Int {
  9_223_372_036_854_775_807 * 9_223_372_036_854_775_807 + 1
}
";
    let expected = BigInt::from(i64::MAX) * BigInt::from(i64::MAX) + 1;
    assert_eq!(value(source, "big"), Value::int(expected));
}

#[test]
fn int_division_truncates_and_remainder_follows_the_dividend() {
    let source = "\
pub fn a() -> Int {
  -7 / 2
}

pub fn b() -> Int {
  -7 % 2
}

pub fn c() -> Int {
  7 % -2
}

pub fn d() -> Int {
  7 / -2
}
";
    assert_eq!(value(source, "a"), int(-3));
    assert_eq!(value(source, "b"), int(-1));
    assert_eq!(value(source, "c"), int(1));
    assert_eq!(value(source, "d"), int(-3));
}

#[test]
fn float_arithmetic() {
    let source = "\
pub fn a() -> Float {
  1.5 * 2.0 + 0.25
}

pub fn b() -> Float {
  -7.5 % 2.0
}
";
    assert_eq!(value(source, "a"), Value::Float(3.25));
    assert_eq!(value(source, "b"), Value::Float(-1.5));
}

#[test]
fn division_by_zero_is_fatal_and_located() {
    let source = "\
pub fn intDivision() -> Int {
  let zero = 0
  10 / zero
}

pub fn intRemainder() -> Int {
  10 % 0
}

pub fn floatDivision() -> Float {
  1.0 / 0.0
}
";
    let fatal = call(source, "intDivision").unwrap_err();
    assert_eq!(fatal.message, "division by zero");
    assert!(!fatal.internal);
    assert_eq!(located_text(source, &fatal), "10 / zero");

    let fatal = call(source, "intRemainder").unwrap_err();
    assert_eq!(fatal.message, "remainder by zero");
    assert_eq!(located_text(source, &fatal), "10 % 0");

    let fatal = call(source, "floatDivision").unwrap_err();
    assert_eq!(fatal.message, "division by zero");
}

#[test]
fn comparisons_and_logic() {
    let source = "\
pub fn a() -> Bool {
  1 < 2 and 2.5 >= 2.5
}

pub fn b() -> Bool {
  [1, 2] == [1, 2] and Some(1) != None
}

pub fn shortCircuit() -> Bool {
  False and 1 / 0 == 1
}

pub fn negation() -> Bool {
  not (True or False)
}
";
    assert_eq!(value(source, "a"), Value::bool(true));
    assert_eq!(value(source, "b"), Value::bool(true));
    assert_eq!(value(source, "shortCircuit"), Value::bool(false));
    assert_eq!(value(source, "negation"), Value::bool(false));
}

/// There is no `option::isSome` (SPEC 13.1, rule 7): it is `o != None`, which type checks for
/// any `Option(T)`, generic code included.
#[test]
fn comparing_with_none_tells_whether_a_value_is_present() {
    let source = "\
pub fn present() -> List(Bool) {
  [1, 0, 2].map(positive).map(isPresent)
}

pub fn inGenericCode() -> List(Bool) {
  [isThere([\"a\"].at(0)), isThere([\"a\"].at(3))]
}

fn positive(n: Int) -> Option(Int) {
  match n > 0 {
    True -> Some(n)
    False -> None
  }
}

fn isPresent(o: Option(Int)) -> Bool {
  o != None
}

fn isThere(o: Option(T)) -> Bool {
  o != None
}
";
    assert_eq!(value(source, "present").show(), "[True, False, True]");
    assert_eq!(value(source, "inGenericCode").show(), "[True, False]");
}

#[test]
fn mixing_int_and_float_is_a_type_error() {
    let source = "\
pub fn mixed() -> Float {
  1 + 2.0
}
";
    let errors = load_errors(&[("main.ifx", source)], "main.ifx");
    assert_error(
        &errors,
        "`+` needs two values of the same type, found `Int` and `Float`",
    );
}

#[test]
fn interpolation_builds_strings() {
    let source = "\
pub fn greeting() -> String {
  let name = \"Ana\"
  \"hello, {name}! \\{literal}\"
}
";
    assert_eq!(
        value(source, "greeting"),
        Value::string("hello, Ana! {literal}")
    );
}

// ----- Matches, constructors and lists --------------------------------------------------------

#[test]
fn matches_on_lists() {
    let source = "\
pub fn result() -> List(Int) {
  [describe([]), describe([7]), describe([1, 2]), describe([1, 2, 3])]
}

fn describe(xs: List(Int)) -> Int {
  match xs {
    [] -> 0
    [x] -> x
    [a, b] -> a + b
    [first, ..rest] -> first * 100 + sum(rest)
  }
}

fn sum(xs: List(Int)) -> Int {
  match xs {
    [] -> 0
    [x, ..rest] -> x + sum(rest)
  }
}

pub fn prepend() -> List(Int) {
  let xs = [2, 3]
  [0, 1, ..xs]
}
";
    let expected = Value::List(vec![int(0), int(7), int(3), int(105)].into_iter().collect());
    assert_eq!(value(source, "result"), expected);
    let expected = Value::List((0..4).map(int).collect());
    assert_eq!(value(source, "prepend"), expected);
}

#[test]
fn matches_on_constructors_and_literals() {
    let source = "\
pub type Shape {
  Circle(radius: Int)
  Rect(width: Int, height: Int)
}

pub fn areas() -> List(Int) {
  [Circle(radius: 2).area(), Rect(width: 2, height: 5).area(), Rect(width: 0, height: 1).area()]
}

fn area(s: Shape) -> Int {
  match s {
    Circle(radius: r) -> 3 * r * r
    Rect(width: 0, height: _) -> -1
    Rect(width: w, height: h) -> w * h
  }
}

pub fn grow() -> Int {
  let r = Rect(width: 2, height: 3)
  let bigger = match r {
    Rect(width: w, height: _) -> Rect(width: w, height: 10)
    other -> other
  }
  match bigger, r {
    Rect(width: w, height: h), Rect(width: _, height: rh) -> w * h + rh
    _, _ -> 0
  }
}

pub fn options() -> List(String) {
  [name(Some(\"x\")), name(None), code(Ok(-1)), code(Err(\"e\"))]
}

fn name(o: Option(String)) -> String {
  match o {
    Some(\"x\") -> \"is x\"
    Some(other) -> other
    None -> \"nothing\"
  }
}

fn code(r: Result(Int, String)) -> String {
  match r {
    Ok(-1) -> \"minus one\"
    Ok(_) -> \"ok\"
    Err(e) -> e
  }
}

pub fn twoSubjects() -> String {
  match 15 % 3, 15 % 5 {
    0, 0 -> \"FizzBuzz\"
    0, _ -> \"Fizz\"
    _, 0 -> \"Buzz\"
    _, _ -> \"none\"
  }
}
";
    let expected = Value::List(vec![int(12), int(10), int(-1)].into_iter().collect());
    assert_eq!(value(source, "areas"), expected);
    assert_eq!(value(source, "grow"), int(23));
    let expected = Value::List(
        ["is x", "nothing", "minus one", "e"]
            .into_iter()
            .map(Value::string)
            .collect(),
    );
    assert_eq!(value(source, "options"), expected);
    assert_eq!(value(source, "twoSubjects"), Value::string("FizzBuzz"));
}

#[test]
fn non_exhaustive_match_does_not_load() {
    // A `match` that misses a case is a compile error (decision 0020), so the interpreter's
    // "no arm matches" check is only a safety net.
    let source = "\
pub fn f() -> Int {
  match 3 {
    0 -> 0
  }
}
";
    let errors = load("main.ifx", &project(&[("main.ifx", source)])).unwrap_err();
    let rendered = render(&errors);
    assert!(
        rendered.contains("this `match` does not cover every `Int`"),
        "{rendered}"
    );
}

// ----- Functions ------------------------------------------------------------------------------

#[test]
fn question_mark_returns_early() {
    let source = "\
pub fn early() -> Result(Int, String) {
  let x = half(8)?
  let y = half(x)?
  Ok(y + 100)
}

pub fn failing() -> Result(Int, String) {
  let x = half(3)?
  Ok(x + 100)
}

pub fn optional() -> Option(Int) {
  let x = None?
  Some(x)
}

pub fn insideLambda() -> Int {
  let attempt = fn(n) { Ok(half(n)? + 1) }
  match attempt(3) {
    Ok(_) -> 1
    Err(_) -> 2
  }
}

fn half(n: Int) -> Result(Int, String) {
  match n % 2 {
    0 -> Ok(n / 2)
    _ -> Err(\"odd\")
  }
}
";
    assert_eq!(value(source, "early"), Value::ok(int(102)));
    assert_eq!(value(source, "failing"), Value::err(Value::string("odd")));
    assert_eq!(value(source, "optional"), Value::none());
    // The lambda returns `Err("odd")` from itself, not from `insideLambda`.
    assert_eq!(value(source, "insideLambda"), int(2));
}

#[test]
fn closures_capture_by_value() {
    let source = "\
pub fn result() -> Int {
  let add = adder(10)
  let twice = compose(add, add)
  twice(1)
}

fn adder(n: Int) -> fn(Int) -> Int {
  fn(x) { x + n }
}

fn compose(f: fn(Int) -> Int, g: fn(Int) -> Int) -> fn(Int) -> Int {
  fn(x) { g(f(x)) }
}

pub fn nested() -> Int {
  let a = 1
  let outer = fn(b) {
    let inner = fn(c) { a + b + c }
    inner(100)
  }
  outer(10)
}

pub fn functionValues() -> Int {
  apply(double, 21)
}

fn apply(f: fn(Int) -> Int, x: Int) -> Int {
  f(x)
}

fn double(x: Int) -> Int {
  x * 2
}
";
    assert_eq!(value(source, "result"), int(21));
    assert_eq!(value(source, "nested"), int(111));
    assert_eq!(value(source, "functionValues"), int(42));
}

#[test]
fn constants_are_evaluated_once_and_may_use_other_constants() {
    let source = "\
pub type Config {
  Config(size: Int, name: String)
}

let base: Int = 40

let answer: Int = base + 2

let config: Config = Config(size: answer, name: \"x\")

pub fn result() -> Int {
  config.size + answer
}
";
    assert_eq!(value(source, "result"), int(84));
}

#[test]
fn tail_calls_do_not_grow_the_stack() {
    let source = "\
pub fn count() -> Int {
  countDown(1_000_000, 0)
}

fn countDown(n: Int, acc: Int) -> Int {
  match n {
    0 -> acc
    _ -> countDown(n - 1, acc + 1)
  }
}

pub fn mutual() -> Bool {
  isEven(100_001)
}

fn isEven(n: Int) -> Bool {
  match n {
    0 -> True
    _ -> isOdd(n - 1)
  }
}

fn isOdd(n: Int) -> Bool {
  match n {
    0 -> False
    _ -> {
      let m = n - 1
      isEven(m)
    }
  }
}

pub fn throughValues() -> Int {
  bounce(100_000, bounceBack)
}

fn bounce(n: Int, next: fn(Int) -> Int) -> Int {
  match n {
    0 -> 0
    _ -> next(n - 1)
  }
}

fn bounceBack(n: Int) -> Int {
  bounce(n, bounceBack)
}
";
    let options = RunOptions {
        max_depth: 200,
        ..RunOptions::default()
    };
    assert_eq!(call_with(source, "count", &options), Ok(int(1_000_000)));
    assert_eq!(
        call_with(source, "mutual", &options),
        Ok(Value::bool(false))
    );
    assert_eq!(call_with(source, "throughValues", &options), Ok(int(0)));
}

#[test]
fn deep_non_tail_recursion_is_a_stack_overflow() {
    let source = "\
pub fn deep() -> Int {
  depth(1000)
}

pub fn shallow() -> Int {
  depth(150)
}

fn depth(n: Int) -> Int {
  match n {
    0 -> 0
    _ -> 1 + depth(n - 1)
  }
}
";
    let options = RunOptions {
        max_depth: 200,
        ..RunOptions::default()
    };
    assert_eq!(call_with(source, "shallow", &options), Ok(int(150)));
    let fatal = call_with(source, "deep", &options).unwrap_err();
    assert_eq!(fatal.message, "stack overflow");
    assert!(!fatal.internal);
    assert_eq!(located_text(source, &fatal), "depth(n - 1)");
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
fn deep_non_tail_recursion_uses_no_native_stack() {
    let source = "\
pub fn deep() -> Int {
  depth(1_000_000)
}

pub fn mutual() -> Int {
  ping(1_000_000)
}

pub fn early() -> Int {
  match firstMissing(1_000_000) {
    Some(n) -> n
    None -> -1
  }
}

fn depth(n: Int) -> Int {
  match n {
    0 -> 0
    _ -> 1 + depth(n - 1)
  }
}

fn ping(n: Int) -> Int {
  match n {
    0 -> 0
    _ -> 1 + pong(n - 1)
  }
}

fn pong(n: Int) -> Int {
  match n {
    0 -> 0
    _ -> 2 + ping(n - 1)
  }
}

// `?` returns from each of the million frames in turn.
fn firstMissing(n: Int) -> Option(Int) {
  match n {
    0 -> None
    _ -> {
      let inner = firstMissing(n - 1)?
      Some(inner + 1)
    }
  }
}
";
    let results = on_small_stack(move || {
        ["deep", "mutual", "early"].map(|name| call(source, name).map(|v| v.show()))
    });
    assert_eq!(
        results,
        [
            Ok("1_000_000".to_string()),
            Ok("1_500_000".to_string()),
            Ok("-1".to_string())
        ]
    );
}

#[test]
fn recursion_past_the_default_limit_is_a_stack_overflow() {
    let source = "\
pub fn deep() -> Int {
  depth(2_000_000)
}

fn depth(n: Int) -> Int {
  match n {
    0 -> 0
    _ -> 1 + depth(n - 1)
  }
}
";
    // `deep` and `depth(2_000_000)` down to `depth(1)` are exactly `MAX_DEPTH` frames.
    assert_eq!(inflexible_eval::MAX_DEPTH, 2_000_000);
    let fatal = on_small_stack(move || call(source, "deep").map(|v| v.show())).unwrap_err();
    assert_eq!(fatal.message, "stack overflow");
    assert!(!fatal.internal);
    assert_eq!(located_text(source, &fatal), "depth(n - 1)");
}

#[test]
fn dropping_deep_values_uses_no_native_stack() {
    // Each value is dropped when the function that built it returns; a recursive drop would
    // overflow the small stack after a few thousand levels.
    let source = "\
type Chain {
  Link(next: Chain)
  End
}

pub fn built() -> Int {
  build(1_000_000).length(0)
}

pub fn accumulated() -> Int {
  accumulate(100_000, End).length(0)
}

pub fn closures() -> Int {
  let add = wrap(100_000, fn(x) { x })
  add(0)
}

fn build(n: Int) -> Chain {
  match n {
    0 -> End
    _ -> Link(next: build(n - 1))
  }
}

fn accumulate(n: Int, chain: Chain) -> Chain {
  match n {
    0 -> chain
    _ -> accumulate(n - 1, Link(next: chain))
  }
}

fn length(chain: Chain, count: Int) -> Int {
  match chain {
    End -> count
    Link(next: next) -> next.length(count + 1)
  }
}

// Closures, each capturing the previous one.
fn wrap(n: Int, k: fn(Int) -> Int) -> fn(Int) -> Int {
  match n {
    0 -> k
    _ -> wrap(n - 1, fn(x) { k(x) + 1 })
  }
}
";
    let results = on_small_stack(move || {
        ["built", "accumulated", "closures"].map(|name| call(source, name).map(|v| v.show()))
    });
    let expected = ["1_000_000", "100_000", "100_000"].map(|text| Ok(text.to_string()));
    assert_eq!(results, expected);
}

#[test]
fn wrong_arity_and_calling_non_functions_are_type_errors() {
    let source = "\
pub fn arity() -> Int {
  f(1, 2)
}

pub fn callsAnInt() -> Int {
  let x = 1
  x(2)
}

fn f(x: Int) -> Int {
  x
}
";
    let errors = load_errors(&[("main.ifx", source)], "main.ifx");
    assert_error(&errors, "`f` takes 1 argument, but 2 were given");
    assert_error(&errors, "`x` is not a function");
}

// ----- Public API -----------------------------------------------------------------------------

#[test]
fn run_main_and_program_queries() {
    let source = "\
pub fn main(console: Console) -> Unit {
  console.print(\"main\")
}

pub fn b() -> Unit {
  hidden()
}

fn hidden() -> Unit {
  Unit
}
";
    let program = load_one(source);
    assert_eq!(entry_module(&program), "main");
    assert_eq!(public_functions(&program, "main"), ["b", "main"]);
    assert!(program.source("main").is_some());
    let mut host = BufferedHost::default();
    assert_eq!(
        run_main(&program, &mut host, &RunOptions::default()),
        Ok(())
    );
    let mut walker = TreeWalker::new(BufferedHost::default(), RunOptions::default());
    assert_eq!(walker.run(&program), Ok(()));
}

#[test]
fn running_a_file_without_main_is_not_an_internal_error() {
    // A library module compiles on its own; running it is the user's mistake, not a bug in
    // inflexible, so the error must not carry the internal note.
    let program = load_one("pub fn helper() -> Int {\n  1\n}\n");
    let mut host = BufferedHost::default();
    let fatal = run_main(&program, &mut host, &RunOptions::default()).expect_err("no main");
    assert!(
        fatal.message.contains("has no `pub fn main"),
        "{}",
        fatal.message
    );
    assert!(!fatal.internal);

    // A private `main` used by a public function compiles too.
    let source = "\
pub fn start(console: Console) -> Unit {
  main(console)
}

fn main(console: Console) -> Unit {
  console.print(\"hi\")
}
";
    let program = load_one(source);
    let fatal = run_main(&program, &mut host, &RunOptions::default()).expect_err("private");
    assert_eq!(fatal.message, "`main` must be `pub`");
    assert!(!fatal.internal);
}

#[test]
fn entry_paths_become_module_paths() {
    let files = project(&[(
        "tests/userTest.ifx",
        "pub fn works() -> Result(Unit, String) {\n  Ok(Unit)\n}\n",
    )]);
    let program = load("tests/userTest.ifx", &files).expect("loads");
    assert_eq!(entry_module(&program), "tests::userTest");
    assert_eq!(public_functions(&program, "tests::userTest"), ["works"]);
    let mut host = BufferedHost::default();
    let result = call_function(
        &program,
        "tests::userTest",
        "works",
        Vec::new(),
        &mut host,
        &RunOptions::default(),
    );
    assert_eq!(result, Ok(Value::ok(Value::unit())));
}

#[test]
fn modules_call_each_other() {
    let files = [
        (
            "main.ifx",
            "\
import geometry::shape

pub fn total() -> Int {
  let s = shape::Shape(side: 3)
  let size = match s {
    Shape(side: side) -> side
  }
  s.area() + size + shape::unit
}
",
        ),
        (
            "geometry/shape.ifx",
            "\
pub type Shape {
  pub Shape(side: Int)
}

pub let unit: Int = 1

pub fn area(s: Shape) -> Int {
  s.side * s.side
}
",
        ),
    ];
    let program = load("main.ifx", &project(&files)).unwrap_or_else(|e| panic!("{}", render(&e)));
    assert!(program.source("geometry::shape").is_some());
    let mut host = BufferedHost::default();
    let result = call_function(
        &program,
        "main",
        "total",
        Vec::new(),
        &mut host,
        &RunOptions::default(),
    );
    assert_eq!(result, Ok(int(13)));
}

#[test]
fn constructors_in_patterns_are_found_from_the_matched_type() {
    // `main` never names `Shape`, so it does not import `shape`: each pattern finds its
    // constructor from the type of the value it matches (decision 0028), nested ones too, and
    // `String` means a `Json` case or a `Resource` case depending on the value.
    let files = [
        (
            "main.ifx",
            "\
import factory

pub fn describe() -> String {
  let shapes = factory::shapes()
  let first = match shapes.at(0) {
    Some(Circle(radius: r)) -> \"circle {r}\"
    Some(Square(side: _)) -> \"square\"
    None -> \"none\"
  }
  let rest = match shapes {
    [_, Square(side: s), .._] -> \"then a square {s}\"
    _ -> \"then something else\"
  }
  let sized = match factory::sized(2) {
    Ok(Square(side: s)) -> s
    Ok(Circle(radius: r)) -> r
    Err(_) -> 0
  }
  let later = fn(x) {
    match x {
      Circle(radius: r) -> r
      Square(side: s) -> s
    }
  }
  \"{first}, {rest}, {sized}, {later(factory::circle(7))}, {text()}\"
}

fn text() -> String {
  let fromJson = match json::parse(\"\\\"j\\\"\") {
    Ok(String(value: s)) -> s
    _ -> \"?\"
  }
  let fromResource = match resource::load(\"name.yaml\") {
    String(value: s) -> s
    _ -> \"?\"
  }
  \"{fromJson}{fromResource}\"
}
",
        ),
        (
            "factory.ifx",
            "\
import shape

pub fn shapes() -> List(Shape) {
  [shape::Circle(radius: 1), shape::Square(side: 3)]
}

pub fn sized(side: Int) -> Result(Shape, String) {
  Ok(shape::Square(side: side))
}

pub fn circle(radius: Int) -> Shape {
  shape::Circle(radius: radius)
}
",
        ),
        (
            "shape.ifx",
            "\
pub type Shape {
  pub Circle(radius: Int)
  pub Square(side: Int)
}
",
        ),
        ("resources/name.yaml", "r\n"),
    ];
    let program = load("main.ifx", &project(&files)).unwrap_or_else(|e| panic!("{}", render(&e)));
    let mut host = BufferedHost::default();
    let result = call_function(
        &program,
        "main",
        "describe",
        Vec::new(),
        &mut host,
        &RunOptions::default(),
    );
    assert_eq!(
        result,
        Ok(Value::string("circle 1, then a square 3, 2, 7, jr"))
    );
}

// ----- Loading and resolution errors ----------------------------------------------------------

#[test]
fn unknown_names_are_errors() {
    let errors = load_errors(
        &[(
            "main.ifx",
            "pub fn main(console: Console) -> Unit {\n  console.print(missing(1))\n}\n",
        )],
        "main.ifx",
    );
    assert_error(&errors, "main.ifx: unknown name `missing`");
}

#[test]
fn unknown_modules_are_errors() {
    let errors = load_errors(
        &[(
            "main.ifx",
            "import nowhere\n\npub fn main(console: Console) -> Unit {\n  console.print(\"\")\n}\n",
        )],
        "main.ifx",
    );
    assert_error(&errors, "main.ifx: unknown module `nowhere`");

    let errors = load_errors(
        &[(
            "main.ifx",
            "pub fn main(console: Console) -> Unit {\n  console.print(user::new())\n}\n",
        )],
        "main.ifx",
    );
    assert_error(&errors, "module `user` is not imported");
}

#[test]
fn private_members_are_not_visible() {
    let errors = load_errors(
        &[
            (
                "main.ifx",
                "import user\n\npub fn main(console: Console) -> Unit {\n  console.print(user::secret())\n}\n",
            ),
            ("user.ifx", "fn secret() -> Unit {\n  Unit\n}\n"),
        ],
        "main.ifx",
    );
    assert_error(
        &errors,
        "main.ifx: function `secret` is private to module `user`",
    );
}

#[test]
fn constructing_outside_the_module_is_an_error() {
    let user = "pub type User {\n  User(name: String)\n}\n";
    let errors = load_errors(
        &[
            (
                "main.ifx",
                "import user\n\npub fn main(console: Console) -> Unit {\n  let u = user::User(name: \"a\")\n  console.print(u.name)\n}\n",
            ),
            ("user.ifx", user),
        ],
        "main.ifx",
    );
    assert_error(
        &errors,
        "values of type `User` can only be constructed inside module `user`",
    );
}

#[test]
fn constructor_fields_are_checked() {
    let source = "\
pub type Point {
  Point(x: Int, y: Int)
}

pub fn a() -> Point {
  Point(x: 1)
}

pub fn b() -> Point {
  Point(x: 1, y: 2, z: 3)
}

pub fn c(p: Point) -> Int {
  match p {
    Point(x: x) -> x
  }
}
";
    let errors = load_errors(&[("main.ifx", source)], "main.ifx");
    assert_error(&errors, "missing field `y` in `Point`");
    assert_error(&errors, "`Point` has no field `z`");
    assert_error(&errors, "missing field `y` in the pattern `Point`");
}

#[test]
fn import_graph_errors() {
    let errors = load_errors(
        &[
            (
                "main.ifx",
                "import a\n\npub fn main(console: Console) -> Unit {\n  console.print(\"\")\n}\n",
            ),
            ("a.ifx", "import b\n"),
            ("b.ifx", "import a\n"),
        ],
        "main.ifx",
    );
    assert_error(&errors, "b.ifx: circular import");

    // Stdlib modules need no import (decision 0028).
    let errors = load_errors(
        &[(
            "main.ifx",
            "import list\n\npub fn main(console: Console) -> Unit {\n  console.print(list::range(0, 2).length().toString())\n}\n",
        )],
        "main.ifx",
    );
    assert_error(
        &errors,
        "main.ifx: the stdlib module `list` needs no import",
    );

    let errors = load_errors(
        &[(
            "main.ifx",
            "pub fn main(console: Console) -> Unit {\n  console.print(\"\")\n  test::equal(1, 1)\n}\n",
        )],
        "main.ifx",
    );
    assert_error(
        &errors,
        "main.ifx: the `test` module can only be used by tests",
    );

    let errors = load_errors(
        &[
            (
                "main.ifx",
                "import list\n\npub fn main(console: Console) -> Unit {\n  console.print(\"\")\n}\n",
            ),
            ("list.ifx", "pub fn x() -> Unit {\n  Unit\n}\n"),
        ],
        "main.ifx",
    );
    assert_error(
        &errors,
        "`list.ifx` has the name of the stdlib module `list`",
    );
}

#[test]
fn syntax_errors_are_reported_per_file() {
    let errors = load_errors(
        &[
            (
                "main.ifx",
                "import user\n\npub fn main(console: Console) -> Unit {\n  console.print(user::broken())\n}\n",
            ),
            ("user.ifx", "pub fn broken( -> Unit {\n  Unit\n}\n"),
        ],
        "main.ifx",
    );
    assert!(
        errors.iter().all(|e| e.starts_with("user.ifx")),
        "{errors:#?}"
    );
    assert!(!errors.is_empty());
}

#[test]
fn an_endless_loop_ends_at_the_step_limit() {
    let source = "\
pub fn forever() -> Int {
  spin(0)
}

pub fn short() -> Int {
  spin(1000)
}

fn spin(n: Int) -> Int {
  match n {
    1000 -> 1000
    _ -> spin(n + 1)
  }
}
";
    let options = RunOptions {
        max_steps: Some(100_000),
        ..RunOptions::default()
    };
    assert_eq!(call_with(source, "short", &options), Ok(int(1000)));
    // Starting past 1000, `spin` never reaches the case that ends it.
    let endless = source.replace("spin(0)", "spin(1001)");
    let fatal = call_with(&endless, "forever", &options).unwrap_err();
    assert!(
        fatal.message.starts_with("the program ran too long"),
        "{}",
        fatal.message
    );
    assert!(!fatal.internal);
    // A run that ends is not affected when no limit is set.
    assert_eq!(
        call_with(source, "forever", &RunOptions::default()),
        Ok(int(1000))
    );
}

#[test]
fn the_step_limit_counts_each_call_separately() {
    let source = "\
pub fn work() -> Int {
  count(0)
}

fn count(n: Int) -> Int {
  match n {
    2000 -> n
    _ -> count(n + 1)
  }
}
";
    let options = RunOptions {
        max_steps: Some(100_000),
        ..RunOptions::default()
    };
    assert_eq!(call_with(source, "work", &options), Ok(int(2000)));
    assert_eq!(call_with(source, "work", &options), Ok(int(2000)));
    let tight = RunOptions {
        max_steps: Some(100),
        ..RunOptions::default()
    };
    assert!(call_with(source, "work", &tight).is_err());
}

#[test]
fn float_has_one_zero() {
    let source = "\
pub fn zeros() -> Result(List(Float), String) {
  let negated = -0.0
  let product = 0.0 * -1.0
  let quotient = 0.0 / -1.0
  let remainder = -1.0 % 1.0
  let smallest = (0.0).min(-0.0)
  let largest = (-0.0).max(-0.0)
  let absolute = (-0.0).absolute()
  let root = (-0.0).squareRoot()?
  let parsed = \"-0.0\".toFloat()?
  let fromJson = json::parse(\"-0.0\")?.toFloat()?
  let fromInt = (-0).toFloat()
  let first = [negated, product, quotient, remainder, smallest, largest]
  Ok(first.append([absolute, root, parsed, fromJson, fromInt]))
}

pub fn printed() -> List(String) {
  let negative = 0.0 * -1.0
  [negative.toString(), \"x{negative}y\", json::serialize([negative])]
}

pub fn equal() -> Bool {
  0.0 * -1.0 == 0.0
}

pub fn unequal() -> Bool {
  0.0 * -1.0 != 0.0
}

pub fn ordered() -> String {
  match (0.0 * -1.0).compare(0.0) {
    Equal -> \"equal\"
    _ -> \"different\"
  }
}

pub fn elements() -> Int {
  let negative = 0.0 * -1.0
  set::fromList([0.0, negative]).length()
}

pub fn keys() -> Int {
  let negative = 0.0 * -1.0
  let entries = [entry::Entry(key: negative, value: 1), entry::Entry(key: 0.0, value: 2)]
  dict::fromList(entries).length()
}
";
    let zeros = value(source, "zeros");
    let Value::Data(result) = &zeros else {
        panic!("not a Result: {zeros:?}");
    };
    assert_eq!(&*result.constructor, "Ok", "{zeros:?}");
    let Value::List(items) = result.fields[0].clone() else {
        panic!("not a list");
    };
    assert_eq!(items.len(), 11);
    for (index, item) in items.iter().enumerate() {
        let Value::Float(x) = item else {
            panic!("not a float");
        };
        assert!(
            !(*x == 0.0 && x.is_sign_negative()),
            "source {index} gave a negative zero"
        );
    }
    assert_eq!(
        value(source, "printed").show(),
        "[\"0.0\", \"x0.0y\", \"[0.0]\"]"
    );
    assert_eq!(value(source, "equal"), Value::bool(true));
    assert_eq!(value(source, "unequal"), Value::bool(false));
    assert_eq!(value(source, "ordered"), Value::string("equal"));
    assert_eq!(value(source, "elements"), int(1));
    assert_eq!(value(source, "keys"), int(1));
}
