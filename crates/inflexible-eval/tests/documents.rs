//! `Json` and `Resource` documents (decision 0024): parsing, serializing, reading by hand and
//! decoding into types, run through the interpreter.
//!
//! Every program defines `pub fn run(text: String)` in `main.ifx`; the text under test is passed
//! as the argument, so it does not have to be written as a string literal. Sources are put in
//! canonical form before loading, so the tests do not depend on how they are wrapped.

use std::collections::BTreeMap;

use inflexible_eval::{BufferedHost, Fatal, FileErrors, RunOptions, Value, call_function, load};
use inflexible_syntax::SourceFile;

fn project(files: &[(&str, &str)]) -> BTreeMap<String, String> {
    files
        .iter()
        .map(|(path, text)| {
            let text = if path.ends_with(".ifx") {
                inflexible_syntax::format(&SourceFile::new(*path, *text))
                    .unwrap_or_else(|_| text.to_string())
            } else {
                text.to_string()
            };
            (path.to_string(), text)
        })
        .collect()
}

fn render(errors: &[FileErrors]) -> Vec<String> {
    errors
        .iter()
        .flat_map(|file| {
            file.diagnostics
                .iter()
                .map(move |d| format!("{}: {}", file.source.name(), d.message))
        })
        .collect()
}

/// Calls `run(text)` of `main.ifx`.
fn call(files: &[(&str, &str)], text: &str) -> Result<Value, Fatal> {
    let program = load("main.ifx", &project(files))
        .unwrap_or_else(|errors| panic!("unexpected errors: {:#?}", render(&errors)));
    let mut host = BufferedHost::default();
    call_function(
        &program,
        "main",
        "run",
        vec![Value::string(text)],
        &mut host,
        &RunOptions::default(),
    )
}

/// The text of a `String` result.
fn string(files: &[(&str, &str)], text: &str) -> String {
    match call(files, text).unwrap_or_else(|fatal| panic!("fatal error: {fatal:?}")) {
        Value::String(text) => text.to_string(),
        other => panic!("expected a String, found {}", other.show()),
    }
}

/// `Ok(text)` or `Err(message)` of a `Result(String, String)`.
fn outcome(files: &[(&str, &str)], text: &str) -> Result<String, String> {
    let value = call(files, text).unwrap_or_else(|fatal| panic!("fatal error: {fatal:?}"));
    match value.as_result().expect("a Result") {
        Ok(Value::String(text)) => Ok(text.to_string()),
        Err(Value::String(text)) => Err(text.to_string()),
        _ => panic!("expected a Result(String, String), found {}", value.show()),
    }
}

fn errors(files: &[(&str, &str)]) -> Vec<String> {
    match load("main.ifx", &project(files)) {
        Ok(_) => panic!("expected errors"),
        Err(errors) => render(&errors),
    }
}

const SHAPE: &str = "
pub type Shape {
  Circle(radius: Float)
  Rect(width: Float, height: Float)
  Empty
}

pub fn fromJson(j: Json) -> Result(Shape, String) {
  j.decode()
}

pub fn make(which: Int) -> Shape {
  match which {
    0 -> Circle(radius: 2.0)
    1 -> Rect(width: 1.5, height: 2.0)
    _ -> Empty
  }
}
";

const USER: &str = "
pub type User {
  User(name: String, age: Int, email: Option(String), tags: List(String))
}

pub fn fromJson(j: Json) -> Result(User, String) {
  let user = j.decode()?
  match user.age < 0 {
    True -> Err(\"age cannot be negative\")
    False -> Ok(user)
  }
}

pub fn make(name: String, age: Int) -> User {
  User(name: name, age: age, email: None, tags: [\"a\", \"b\"])
}
";

// ----- parse and serialize --------------------------------------------------------------------

const ROUNDTRIP: &str = "
pub fn run(text: String) -> String {
  match json::parse(text) {
    Ok(j) -> json::serialize(j)
    Err(e) -> e
  }
}
";

fn roundtrip(json: &str) -> String {
    string(&[("main.ifx", ROUNDTRIP)], json)
}

#[test]
fn parse_reads_every_kind_of_value_and_serialize_writes_it_back() {
    for json in [
        "null",
        "true",
        "false",
        "0",
        "-12",
        "123456789012345678901234567890",
        "1.5",
        "-0.25",
        "\"text\"",
        "[]",
        "{}",
        "[1,[2,[3]]]",
        "{\"b\":1,\"a\":[true,null],\"c\":{\"d\":\"e\"}}",
        "\"quote \\\" slash \\\\ newline \\n tab \\t\"",
    ] {
        assert_eq!(roundtrip(json), json, "round trip of {json}");
    }
    // Whitespace, exponents and escapes are read, and the output is compact.
    assert_eq!(roundtrip(" { \"a\" : [ 1 , 2 ] } "), "{\"a\":[1,2]}");
    assert_eq!(roundtrip("1e2"), "100.0");
    assert_eq!(
        roundtrip("\"\\u00e9\\ud83d\\ude00\\/\""),
        "\"\u{e9}\u{1f600}/\""
    );
    assert_eq!(roundtrip("\"\\u0001\""), "\"\\u0001\"");
}

#[test]
fn parse_reports_where_the_text_is_wrong() {
    let result = |json: &str| {
        outcome(
            &[(
                "main.ifx",
                "
pub fn run(text: String) -> Result(String, String) {
  let j = json::parse(text)?
  Ok(json::serialize(j))
}
",
            )],
            json,
        )
        .expect_err(json)
    };
    for (json, message) in [
        (
            "",
            "line 1, column 1: expected a value, found the end of the text",
        ),
        ("[1, 2", "line 1, column 6: expected `,` or `]`"),
        (
            "{\"a\": 1,}",
            "line 1, column 9: expected a field name in quotes",
        ),
        ("{\"a\" 1}", "line 1, column 6: expected `:`"),
        (
            "[1]\nx",
            "line 2, column 1: unexpected text after the value",
        ),
        ("01", "unexpected text after the value"),
        ("1.", "expected a digit after the `.`"),
        ("-", "expected a digit"),
        ("1e", "expected a digit in the exponent"),
        ("tru", "expected a value"),
        ("\"open", "the text ends inside a string"),
        ("\"a\\qb\"", "unknown escape"),
        ("\"\\ud800\"", "other half"),
        ("\"\\u12\"", "four hexadecimal digits"),
        ("{\"a\": 1, \"a\": 2}", "duplicate field `a`"),
        ("1e999", "too large for a Float"),
        ("'a'", "expected a value"),
        ("NaN", "expected a value"),
    ] {
        let error = result(json);
        assert!(error.contains(message), "{json:?}: {error}");
        assert!(error.starts_with("invalid JSON at line"), "{error}");
    }
}

#[test]
fn parse_limits_how_deep_a_document_nests() {
    let deep = format!("{}{}", "[".repeat(300), "]".repeat(300));
    assert!(roundtrip(&deep).contains("nested more than 256 levels"));
    let fine = format!("{}{}", "[".repeat(200), "]".repeat(200));
    assert_eq!(roundtrip(&fine), fine);
}

#[test]
fn serialize_writes_records_sum_types_and_options() {
    let main = "
import shape
import user

pub fn run(text: String) -> String {
  let ana = user::make(text, 30)
  [
    json::serialize(shape::make(0)),
    json::serialize(shape::make(1)),
    json::serialize(shape::make(2)),
    json::serialize(ana),
    json::serialize(Some(1)),
    json::serialize(ana.email),
  ].join(\"|\")
}
";
    let shape = SHAPE;
    let user = USER;
    let output = string(
        &[("main.ifx", main), ("shape.ifx", shape), ("user.ifx", user)],
        "Ana",
    );
    assert_eq!(
        output,
        [
            "{\"type\":\"Circle\",\"radius\":2.0}",
            "{\"type\":\"Rect\",\"width\":1.5,\"height\":2.0}",
            "\"Empty\"",
            "{\"name\":\"Ana\",\"age\":30,\"email\":null,\"tags\":[\"a\",\"b\"]}",
            "1",
            "null",
        ]
        .join("|")
    );
}

#[test]
fn serialize_writes_dates_dicts_pairs_and_large_numbers() {
    let main = "
pub fn run(text: String) -> String {
  match build(text) {
    Ok(output) -> output
    Err(e) -> e
  }
}

fn build(text: String) -> Result(String, String) {
  let day = date::fromString(text)?
  let big = 1_000_000_000_000 * 1_000_000_000_000
  Ok([
    json::serialize(day),
    json::serialize(time::new(9, 30, 0)?),
    json::serialize(zone::utc),
    json::serialize(dict::fromList([entry::Entry(key: \"b\", value: 1), entry::Entry(key: \"a\", value: 2)])),
    json::serialize(pair::Pair(first: 1, second: \"x\")),
    json::serialize(entry::Entry(key: \"k\", value: True)),
    json::serialize(2.0),
    json::serialize(big),
    json::serialize(day.weekday()),
  ].join(\"|\"))
}
";
    assert_eq!(
        string(&[("main.ifx", main)], "2026-12-31"),
        [
            "\"2026-12-31\"",
            "\"09:30:00\"",
            "\"UTC\"",
            "{\"a\":2,\"b\":1}",
            "{\"first\":1,\"second\":\"x\"}",
            "{\"key\":\"k\",\"value\":true}",
            "2.0",
            "1000000000000000000000000",
            "\"Thursday\"",
        ]
        .join("|")
    );
}

#[test]
fn serialize_escapes_text() {
    let main = "
pub fn run(text: String) -> String {
  json::serialize(text)
}
";
    assert_eq!(
        string(&[("main.ifx", main)], "a\"b\\c\nd\u{1}"),
        "\"a\\\"b\\\\c\\nd\\u0001\""
    );
}

// ----- reading by hand ------------------------------------------------------------------------

const DOCUMENT: &str = "{\"server\": {\"host\": \"localhost\", \"port\": 8080, \"tls\": false, \"ratio\": 0.5}, \"servers\": [{\"name\": \"a\"}, {\"name\": 7}], \"nothing\": null}";

fn reading(body: &str) -> Result<String, String> {
    let source = format!(
        "pub fn run(text: String) -> Result(String, String) {{\n  let j = json::parse(text)?\n{body}\n}}\n"
    );
    outcome(&[("main.ifx", &source)], DOCUMENT)
}

#[test]
fn documents_are_read_by_hand() {
    assert_eq!(
        reading(
            "  let port = j.field(\"server\")?.field(\"port\")?.toInt()?\n  Ok(port.toString())"
        ),
        Ok("8080".to_string())
    );
    assert_eq!(
        reading("  Ok(j.field(\"server\")?.field(\"host\")?.toString()?)"),
        Ok("localhost".to_string())
    );
    assert_eq!(
        reading("  Ok(j.field(\"server\")?.field(\"ratio\")?.toFloat()?.toString())"),
        Ok("0.5".to_string())
    );
    // An `Int` document is also a valid `Float`.
    assert_eq!(
        reading("  Ok(j.field(\"server\")?.field(\"port\")?.toFloat()?.toString())"),
        Ok("8080.0".to_string())
    );
    assert_eq!(
        reading(
            "  match j.field(\"server\")?.field(\"tls\")?.toBool()? {\n    True -> Ok(\"on\")\n    False -> Ok(\"off\")\n  }"
        ),
        Ok("off".to_string())
    );
    assert_eq!(
        reading("  Ok(j.field(\"servers\")?.at(0)?.field(\"name\")?.toString()?)"),
        Ok("a".to_string())
    );
    assert_eq!(
        reading("  Ok(j.field(\"servers\")?.toList()?.length().toString())"),
        Ok("2".to_string())
    );
}

#[test]
fn reading_errors_name_the_path() {
    let cases = [
        (
            "  Ok(j.field(\"server\")?.field(\"port\")?.toString()?)",
            "expected String at `server.port`, found Int",
        ),
        (
            "  Ok(j.field(\"server\")?.field(\"missing\")?.toString()?)",
            "missing field `missing` in `server`",
        ),
        (
            "  Ok(j.field(\"absent\")?.toString()?)",
            "missing field `absent`",
        ),
        ("  Ok(j.toString()?)", "expected String, found Object"),
        (
            "  Ok(j.field(\"servers\")?.at(1)?.field(\"name\")?.toString()?)",
            "expected String at `servers[1].name`, found Int",
        ),
        (
            "  Ok(j.field(\"servers\")?.at(2)?.toString()?)",
            "index 2 is out of range at `servers`: the list has 2 items",
        ),
        (
            "  Ok(j.field(\"server\")?.at(0)?.toString()?)",
            "expected List at `server`, found Object",
        ),
        (
            "  Ok(j.field(\"servers\")?.field(\"x\")?.toString()?)",
            "expected Object at `servers`, found List",
        ),
        (
            "  Ok(j.field(\"nothing\")?.toInt()?.toString())",
            "expected Int at `nothing`, found Null",
        ),
        (
            "  Ok(j.field(\"server\")?.field(\"tls\")?.toList()?.length().toString())",
            "expected List at `server.tls`, found Bool",
        ),
        (
            "  match j.field(\"server\")?.field(\"host\")?.toBool()? {\n    True -> Ok(\"t\")\n    False -> Ok(\"f\")\n  }",
            "expected Bool at `server.host`, found String",
        ),
    ];
    for (body, message) in cases {
        let error = reading(body).expect_err(body);
        assert_eq!(error, message, "{body}");
    }
}

#[test]
fn the_items_of_a_list_carry_their_paths() {
    let source = "
pub fn run(text: String) -> Result(String, String) {
  let items = json::parse(text)?.field(\"servers\")?.toList()?
  names(items, \"\")
}

fn names(items: List(Json), found: String) -> Result(String, String) {
  match items {
    [] -> Ok(found)
    [item, ..rest] -> {
      let name = item.field(\"name\")?.toString()?
      names(rest, \"{found}{name}\")
    }
  }
}
";
    assert_eq!(
        outcome(&[("main.ifx", source)], DOCUMENT),
        Err("expected String at `servers[1].name`, found Int".to_string())
    );
}

// ----- decode ---------------------------------------------------------------------------------

const READ_USER: &str = "
import user

pub fn run(text: String) -> Result(String, String) {
  let u = user::fromJson(json::parse(text)?)?
  Ok(json::serialize(u))
}
";

fn read_user(json: &str) -> Result<String, String> {
    outcome(&[("main.ifx", READ_USER), ("user.ifx", USER)], json)
}

#[test]
fn decode_reads_records_with_options_and_lists() {
    assert_eq!(
        read_user("{\"name\": \"Ana\", \"age\": 30, \"email\": \"a@x.org\", \"tags\": [\"x\"]}"),
        Ok("{\"name\":\"Ana\",\"age\":30,\"email\":\"a@x.org\",\"tags\":[\"x\"]}".to_string())
    );
    // An optional field may be null or absent; extra fields are ignored.
    assert_eq!(
        read_user("{\"name\": \"Ana\", \"age\": 30, \"email\": null, \"tags\": [], \"extra\": 1}"),
        Ok("{\"name\":\"Ana\",\"age\":30,\"email\":null,\"tags\":[]}".to_string())
    );
    assert_eq!(
        read_user("{\"name\": \"Ana\", \"age\": 30, \"tags\": []}"),
        Ok("{\"name\":\"Ana\",\"age\":30,\"email\":null,\"tags\":[]}".to_string())
    );
}

#[test]
fn decode_errors_name_the_path() {
    for (json, message) in [
        ("{\"age\": 30, \"tags\": []}", "missing field `name`"),
        (
            "{\"name\": \"Ana\", \"age\": \"30\", \"tags\": []}",
            "expected Int at `age`, found String",
        ),
        (
            "{\"name\": \"Ana\", \"age\": 30.5, \"tags\": []}",
            "expected Int at `age`, found Float",
        ),
        (
            "{\"name\": \"Ana\", \"age\": 30, \"tags\": [\"a\", 1]}",
            "expected String at `tags[1]`, found Int",
        ),
        (
            "{\"name\": \"Ana\", \"age\": 30, \"tags\": {}}",
            "expected List at `tags`, found Object",
        ),
        (
            "{\"name\": \"Ana\", \"age\": 30, \"email\": 5, \"tags\": []}",
            "expected String at `email`, found Int",
        ),
        ("[1]", "expected Object, found List"),
        ("\"x\"", "expected Object, found String"),
        (
            "{\"name\": \"Ana\", \"age\": -1, \"tags\": []}",
            "age cannot be negative",
        ),
    ] {
        assert_eq!(read_user(json), Err(message.to_string()), "{json}");
    }
}

#[test]
fn decode_reads_sum_types() {
    let main = "
import shape

pub fn run(text: String) -> Result(String, String) {
  let s = shape::fromJson(json::parse(text)?)?
  Ok(json::serialize(s))
}
";
    let read = |json: &str| outcome(&[("main.ifx", main), ("shape.ifx", SHAPE)], json);
    assert_eq!(
        read("{\"type\": \"Circle\", \"radius\": 2.0}"),
        Ok("{\"type\":\"Circle\",\"radius\":2.0}".to_string())
    );
    // An `Int` is a valid `Float`.
    assert_eq!(
        read("{\"type\": \"Rect\", \"width\": 1, \"height\": 2.5}"),
        Ok("{\"type\":\"Rect\",\"width\":1.0,\"height\":2.5}".to_string())
    );
    assert_eq!(read("\"Empty\""), Ok("\"Empty\"".to_string()));
    for (json, message) in [
        (
            "{\"type\": \"Triangle\"}",
            "unknown case `Triangle` of Shape: expected `Circle`, `Rect`, `Empty`",
        ),
        ("\"Square\"", "unknown case `Square` of Shape"),
        ("{\"radius\": 2.0}", "missing field `type`"),
        ("{\"type\": 1}", "expected String at `type`, found Int"),
        ("{\"type\": \"Circle\"}", "missing field `radius`"),
        ("\"Circle\"", "`Circle` has fields: write an object"),
        ("3", "expected String or Object, found Int"),
    ] {
        let error = read(json).expect_err(json);
        assert!(error.contains(message), "{json}: {error}");
    }
}

const ADDRESS: &str = "
pub type Address {
  Address(city: String)
}

pub fn fromJson(j: Json) -> Result(Address, String) {
  let address = j.decode()?
  match address.city.isEmpty() {
    True -> Err(\"city cannot be empty\")
    False -> Ok(address)
  }
}
";

const CUSTOMER: &str = "
import address

pub type Customer {
  Customer(name: String, home: Address, others: List(Address), work: Option(Address))
}

pub fn fromJson(j: Json) -> Result(Customer, String) {
  j.decode()
}
";

#[test]
fn decode_reads_types_of_other_modules_with_their_conversion() {
    let main = "
import customer

pub fn run(text: String) -> Result(String, String) {
  let c = customer::fromJson(json::parse(text)?)?
  Ok(json::serialize(c))
}
";
    let read = |json: &str| {
        outcome(
            &[
                ("main.ifx", main),
                ("customer.ifx", CUSTOMER),
                ("address.ifx", ADDRESS),
            ],
            json,
        )
    };
    assert_eq!(
        read(
            "{\"name\": \"Ana\", \"home\": {\"city\": \"Lisbon\"}, \"others\": [{\"city\": \"Porto\"}]}"
        ),
        Ok("{\"name\":\"Ana\",\"home\":{\"city\":\"Lisbon\"},\"others\":[{\"city\":\"Porto\"}],\"work\":null}".to_string())
    );
    // The nested module validates its own part, and the error says where it is.
    assert_eq!(
        read("{\"name\": \"Ana\", \"home\": {\"city\": \"\"}, \"others\": []}"),
        Err("city cannot be empty (reading `Address` at `home`)".to_string())
    );
    assert_eq!(
        read(
            "{\"name\": \"Ana\", \"home\": {\"city\": \"x\"}, \"others\": [{\"city\": \"y\"}, {\"city\": \"\"}]}"
        ),
        Err("city cannot be empty (reading `Address` at `others[1]`)".to_string())
    );
    // Errors of the nested module's own decoding carry the whole path.
    assert_eq!(
        read("{\"name\": \"Ana\", \"home\": {\"city\": 3}, \"others\": []}"),
        Err("expected String at `home.city`, found Int (reading `Address` at `home`)".to_string())
    );
    assert_eq!(
        read(
            "{\"name\": \"Ana\", \"home\": {\"city\": \"x\"}, \"others\": [], \"work\": {\"city\": \"\"}}"
        ),
        Err("city cannot be empty (reading `Address` at `work`)".to_string())
    );
}

#[test]
fn decode_reads_dicts_dates_and_documents() {
    let event = "
pub type Event {
  Event(day: Date, at: Instant, scores: Dict(String, Int), extra: Json)
}

pub fn fromJson(j: Json) -> Result(Event, String) {
  j.decode()
}
";
    let main = "
import event

pub fn run(text: String) -> Result(String, String) {
  let e = event::fromJson(json::parse(text)?)?
  Ok(json::serialize(e))
}
";
    let read = |json: &str| outcome(&[("main.ifx", main), ("event.ifx", event)], json);
    assert_eq!(
        read(
            "{\"day\": \"2026-12-31\", \"at\": \"2026-12-31T10:00:00-03:00\", \"scores\": {\"b\": 2, \"a\": 1}, \"extra\": [1, {\"k\": null}]}"
        ),
        Ok("{\"day\":\"2026-12-31\",\"at\":\"2026-12-31T13:00:00Z\",\"scores\":{\"a\":1,\"b\":2},\"extra\":[1,{\"k\":null}]}".to_string())
    );
    let error =
        read("{\"day\": \"2026-13-01\", \"at\": \"x\", \"scores\": {}, \"extra\": 1}").unwrap_err();
    assert!(error.starts_with("invalid Date at `day`: "), "{error}");
    let error =
        read("{\"day\": \"2026-12-31\", \"at\": \"x\", \"scores\": {}, \"extra\": 1}").unwrap_err();
    assert!(error.starts_with("invalid Instant at `at`: "), "{error}");
    assert_eq!(
        read(
            "{\"day\": \"2026-12-31\", \"at\": \"2026-12-31T10:00:00Z\", \"scores\": {\"a\": \"x\"}, \"extra\": 1}"
        ),
        Err("expected Int at `scores.a`, found String".to_string())
    );
}

#[test]
fn decode_reads_recursive_types() {
    let tree = "
pub type Tree {
  Leaf(value: Int)
  Node(left: Tree, right: Tree)
}

pub fn fromJson(j: Json) -> Result(Tree, String) {
  j.decode()
}

pub fn sum(t: Tree) -> Int {
  match t {
    Leaf(value: v) -> v
    Node(left: l, right: r) -> l.sum() + r.sum()
  }
}
";
    let main = "
import tree

pub fn run(text: String) -> Result(String, String) {
  let t = tree::fromJson(json::parse(text)?)?
  Ok(\"{json::serialize(t)} {t.sum()}\")
}
";
    let read = |json: &str| outcome(&[("main.ifx", main), ("tree.ifx", tree)], json);
    // A `Leaf` has a field, so it is an object.
    let error = read("{\"type\": \"Node\", \"left\": \"Leaf\", \"right\": 1}").unwrap_err();
    assert!(error.contains("`Leaf` has fields at `left`"), "{error}");
    assert_eq!(
        read(
            "{\"type\": \"Node\", \"left\": {\"type\": \"Leaf\", \"value\": 1}, \"right\": {\"type\": \"Leaf\", \"value\": 2}}"
        ),
        Ok("{\"type\":\"Node\",\"left\":{\"type\":\"Leaf\",\"value\":1},\"right\":{\"type\":\"Leaf\",\"value\":2}} 3".to_string())
    );
}

// ----- resources ------------------------------------------------------------------------------

const CONFIG: &str = "
pub type Config {
  Config(
    name: String,
    port: Int,
    debug: Bool,
    ratio: Float,
    tags: List(String),
    mode: Option(String),
    banner: String,
  )
}

pub fn fromResource(r: Resource) -> Result(Config, String) {
  r.decode()
}
";

const LOAD_CONFIG: &str = "
import config

pub fn run(text: String) -> Result(String, String) {
  let c = config::fromResource(resource::load(\"config.yaml\"))?
  Ok(\"{json::serialize(c)}{text}\")
}
";

#[test]
fn resources_are_loaded_at_compile_time_and_decoded() {
    let yaml = "\
# the configuration
name: demo
port: 8080
debug: no
ratio: 2
tags:
  - alpha
  - 0755
mode: null
banner: |
  Hello,
  World.
";
    let files = [
        ("main.ifx", LOAD_CONFIG),
        ("config.ifx", CONFIG),
        ("resources/config.yaml", yaml),
    ];
    // `no` is text, so `debug` is not a Bool: the document says what it holds.
    assert_eq!(
        outcome(&files, ""),
        Err("expected Bool at `debug`, found String".to_string())
    );
    let fixed = yaml.replace("debug: no", "debug: false");
    let files = [
        ("main.ifx", LOAD_CONFIG),
        ("config.ifx", CONFIG),
        ("resources/config.yaml", &fixed),
    ];
    assert_eq!(
        outcome(&files, "!"),
        Ok("{\"name\":\"demo\",\"port\":8080,\"debug\":false,\"ratio\":2.0,\"tags\":[\"alpha\",\"0755\"],\"mode\":null,\"banner\":\"Hello,\\nWorld.\\n\"}!".to_string())
    );
}

#[test]
fn resources_are_read_by_hand_too() {
    let main = "
pub fn run(text: String) -> Result(String, String) {
  let r = resource::load(\"texts/welcome.yaml\")
  let title = r.field(\"title\")?.toString()?
  let lines = r.field(\"lines\")?.toList()?
  match lines.at(1) {
    Some(line) -> Ok(\"{title}{text}{line.toString()?}\")
    None -> Err(\"no second line\")
  }
}
";
    let yaml = "title: Welcome\nlines:\n  - first\n  - second\n";
    assert_eq!(
        outcome(
            &[("main.ifx", main), ("resources/texts/welcome.yaml", yaml)],
            ": "
        ),
        Ok("Welcome: second".to_string())
    );
    let wrong = "title: 3\nlines:\n  - x\n";
    assert_eq!(
        outcome(
            &[("main.ifx", main), ("resources/texts/welcome.yaml", wrong)],
            ""
        ),
        Err("expected String at `title`, found Int".to_string())
    );
}

#[test]
fn a_negative_zero_in_a_document_is_the_one_zero() {
    let main = "
pub fn run(text: String) -> Result(String, String) {
  let r = resource::load(\"zero.yaml\")
  let fromResource = r.field(\"x\")?.toFloat()?
  let fromJson = json::parse(text)?.toFloat()?
  match fromResource == fromJson {
    True -> Ok(\"{fromResource} {fromJson} same\")
    False -> Ok(\"{fromResource} {fromJson} different\")
  }
}
";
    assert_eq!(
        outcome(
            &[("main.ifx", main), ("resources/zero.yaml", "x: -0.0\n")],
            "-0.0"
        ),
        Ok("0.0 0.0 same".to_string())
    );
}

#[test]
fn a_resource_can_be_serialized() {
    let main = "
pub fn run(text: String) -> String {
  let r = resource::load(\"a.yaml\")
  \"{json::serialize(r)}{text}\"
}
";
    assert_eq!(
        string(
            &[
                ("main.ifx", main),
                (
                    "resources/a.yaml",
                    "list:\n  - 1\n  - two\nflag: true\nnothing:\n"
                )
            ],
            ""
        ),
        "{\"list\":[1,\"two\"],\"flag\":true,\"nothing\":null}"
    );
}

#[test]
fn resource_errors_are_compile_errors() {
    let main = "
pub fn run(text: String) -> Resource {
  resource::load(\"a.yaml\")
}
";
    let main = main.replace("run(text: String)", "run()");
    let missing = errors(&[("main.ifx", &main)]);
    assert!(
        missing
            .iter()
            .any(|e| e.contains("resource `a.yaml` not found")),
        "{missing:?}"
    );
    let invalid = errors(&[("main.ifx", &main), ("resources/a.yaml", "a: 1\na: 2\n")]);
    assert!(
        invalid
            .iter()
            .any(|e| e.contains("`resources/a.yaml` is not valid YAML")),
        "{invalid:?}"
    );
    assert!(
        invalid
            .iter()
            .any(|e| e == "resources/a.yaml: duplicate key `a`"),
        "{invalid:?}"
    );
}

#[test]
fn a_resource_that_does_not_fit_its_type_is_reported_where_it_is_read() {
    // The checker knows the type a file is read into, not what the file holds: the conversion
    // reports the mismatch, with the path.
    let files = [
        ("main.ifx", LOAD_CONFIG),
        ("config.ifx", CONFIG),
        ("resources/config.yaml", "name: x\n"),
    ];
    assert_eq!(outcome(&files, ""), Err("missing field `port`".to_string()));
}
