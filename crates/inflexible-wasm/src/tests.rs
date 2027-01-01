use super::*;
use serde_json::{Value, json};

fn check_value(text: &str) -> Value {
    serde_json::from_str(&check_json(text)).expect("check_json returns valid JSON")
}

#[test]
fn valid_code_has_no_diagnostics() {
    assert_eq!(
        check_json("fn f() -> Int {\n  1\n}\n"),
        r#"{"diagnostics":[]}"#
    );
}

#[test]
fn lexical_error_with_help() {
    assert_eq!(
        check_value("fn f() -> Int {\n  'a'\n}\n"),
        json!({
            "diagnostics": [{
                "message": "strings use double quotes",
                "help": "write \"a\"",
                "primary": {
                    "message": "",
                    "startLine": 2, "startColumn": 3, "endLine": 2, "endColumn": 6
                },
                "secondary": []
            }]
        })
    );
}

#[test]
fn lexical_error_with_secondary_label() {
    let value = check_value("fn f() -> Int {\n  (1]\n}\n");
    assert_eq!(
        value["diagnostics"][0],
        json!({
            "message": "unclosed `(`",
            "help": null,
            "primary": {
                "message": "this delimiter is never closed",
                "startLine": 2, "startColumn": 3, "endLine": 2, "endColumn": 4
            },
            "secondary": [{
                "message": "the enclosing delimiter ends here",
                "startLine": 3, "startColumn": 1, "endLine": 3, "endColumn": 2
            }]
        })
    );
}

#[test]
fn syntax_error_with_help_and_secondary_label() {
    assert_eq!(
        check_value("import list\nimport list\n"),
        json!({
            "diagnostics": [{
                "message": "`list` is imported twice",
                "help": "remove this line",
                "primary": {
                    "message": "repeated import",
                    "startLine": 2, "startColumn": 1, "endLine": 2, "endColumn": 12
                },
                "secondary": [{
                    "message": "first imported here",
                    "startLine": 1, "startColumn": 1, "endLine": 1, "endColumn": 12
                }]
            }]
        })
    );
}

#[test]
fn empty_spans_are_reported_as_is() {
    let value = check_value("fn f() -> Int {\n  1 +\n}\n");
    let primary = &value["diagnostics"][0]["primary"];
    assert_eq!(
        value["diagnostics"][0]["message"],
        "expected an expression, found end of line"
    );
    assert_eq!(
        primary,
        &json!({
            "message": "expected an expression",
            "startLine": 2, "startColumn": 6, "endLine": 2, "endColumn": 6
        })
    );
}

#[test]
fn columns_count_utf16_code_units() {
    // The emoji is one character but two UTF-16 code units (and four bytes), so `é` starts at
    // character column 7, UTF-16 column 8 and byte column 10.
    let value = check_value("fn f() -> Int {\n  \"🎉\" é\n}\n");
    let primary = &value["diagnostics"][0]["primary"];
    assert_eq!(
        value["diagnostics"][0]["message"],
        "unexpected character `é`"
    );
    assert_eq!(primary["startLine"], 2);
    assert_eq!(primary["startColumn"], 8);
    assert_eq!(primary["endLine"], 2);
    assert_eq!(primary["endColumn"], 9);

    // `ç` and `ã` are two bytes each but a single UTF-16 code unit.
    let value = check_value("fn f() -> Int {\n  \"çã\" ++ x\n}\n");
    let primary = &value["diagnostics"][0]["primary"];
    assert_eq!(primary["startColumn"], 9);
    assert_eq!(primary["endColumn"], 10);
}

#[test]
fn positions_clamp_out_of_range_offsets() {
    let text = "ab\n🎉";
    assert_eq!(position(text, 3), Position { line: 2, column: 1 });
    assert_eq!(position(text, 5), Position { line: 2, column: 1 });
    assert_eq!(position(text, 7), Position { line: 2, column: 3 });
    assert_eq!(position(text, 100), Position { line: 2, column: 3 });
}

#[test]
fn dump_ast_renders_the_tree() {
    assert_eq!(
        dump_ast("fn f() -> Int {\n  1\n}\n"),
        "fn f() -> Int @1:1-3:2\n  block @1:15-3:2\n    int 1 @2:3-2:4\n"
    );
}

#[test]
fn dump_ast_renders_partial_trees_when_there_are_errors() {
    let text = "fn f() -> Int {\n  1 +\n}\n";
    assert!(!check(text).diagnostics.is_empty());
    assert!(dump_ast(text).starts_with("fn f() -> Int @1:1-3:2\n"));
}

#[test]
fn version_matches_the_crate() {
    assert_eq!(version(), env!("CARGO_PKG_VERSION"));
}

// ----- checkProject ----------------------------------------------------------------------

fn files_json(files: &[(&str, &str)]) -> String {
    let files: Vec<Value> = files
        .iter()
        .map(|(name, source)| json!({ "name": name, "source": source }))
        .collect();
    Value::Array(files).to_string()
}

fn check_project_value(files: &[(&str, &str)]) -> Value {
    serde_json::from_str(&check_project_json(&files_json(files)))
        .expect("check_project_json returns valid JSON")
}

const USER: &str = "pub type User {\n  User(name: String)\n}\n\npub fn new(name: String) -> User {\n  User(name: name)\n}\n\npub fn greet(u: User) -> String {\n  \"hi, {u.name}\"\n}\n";

#[test]
fn check_project_lists_every_file_in_order() {
    let main = "import user\n\npub fn main(system: System) -> Unit {\n  let console = system.console()\n  console.print(user::new(\"Ana\").greet())\n}\n";
    assert_eq!(
        check_project_value(&[("main.ifx", main), ("user.ifx", USER)]),
        json!({
            "files": [
                { "file": "main.ifx", "diagnostics": [] },
                { "file": "user.ifx", "diagnostics": [] },
            ],
            "error": null,
        })
    );
}

#[test]
fn check_project_reports_resolution_errors_across_files() {
    let main = "import user\n\npub fn main(system: System) -> Unit {\n  let console = system.console()\n  let u = user::new(\"Ana\")\n  console.print(user::greet(u))\n  console.print(nobody)\n}\n";
    let value = check_project_value(&[("main.ifx", main), ("user.ifx", USER)]);
    assert_eq!(value["error"], Value::Null, "{value}");
    assert_eq!(
        value["files"][1],
        json!({ "file": "user.ifx", "diagnostics": [] })
    );
    let diagnostics = &value["files"][0]["diagnostics"];
    let summary: Vec<(String, u64, u64)> = diagnostics
        .as_array()
        .expect("diagnostics array")
        .iter()
        .map(|d| {
            (
                d["message"].as_str().unwrap_or_default().to_string(),
                d["primary"]["startLine"].as_u64().unwrap_or_default(),
                d["primary"]["startColumn"].as_u64().unwrap_or_default(),
            )
        })
        .collect();
    assert_eq!(
        summary,
        [
            (
                "`user::greet` is a method: call it on its first argument".to_string(),
                6,
                17
            ),
            ("unknown name `nobody`".to_string(), 7, 17),
        ]
    );
    assert_eq!(diagnostics[0]["help"], "write `u.greet()`");
    assert_eq!(diagnostics[0]["primary"]["endColumn"], 28);
}

#[test]
fn check_project_reports_syntax_errors_and_unimported_files() {
    let value = check_project_value(&[
        (
            "main.ifx",
            "pub fn main(system: System) -> Unit {\n  'a'\n}\n",
        ),
        (
            "tests/mainTest.ifx",
            "import test\n\npub fn works() -> Result(Unit, String) {\n  test::equal(1, missing)\n}\n",
        ),
    ]);
    assert_eq!(value["files"][0]["file"], "main.ifx");
    assert_eq!(
        value["files"][0]["diagnostics"][0]["message"],
        "strings use double quotes"
    );
    assert_eq!(value["files"][1]["file"], "tests/mainTest.ifx");
    assert_eq!(
        value["files"][1]["diagnostics"][0]["message"],
        "unknown name `missing`"
    );
    assert_eq!(
        value["files"][1]["diagnostics"][0]["primary"]["startLine"],
        4
    );
}

#[test]
fn check_project_columns_count_utf16_code_units() {
    let main = "pub fn main(system: System) -> Unit {\n  let s = \"🎉\"\n  oops\n}\n";
    let value = check_project_value(&[("main.ifx", main)]);
    let primary = &value["files"][0]["diagnostics"][0]["primary"];
    assert_eq!(primary["startLine"], 3, "{value}");
    assert_eq!(primary["startColumn"], 3, "{value}");
    let main = "pub fn greeting() -> String {\n  \"🎉{oops}\"\n}\n";
    let value = check_project_value(&[("main.ifx", main)]);
    let primary = &value["files"][0]["diagnostics"][0]["primary"];
    // `  "` is 3 units and the emoji is 2 more, then `{`.
    assert_eq!(primary["startColumn"], 7, "{value}");
    assert_eq!(primary["endColumn"], 11, "{value}");
}

#[test]
fn check_project_reports_missing_cases_and_unreachable_arms() {
    let main = "pub fn name(x: Option(Int)) -> String {\n  match x {\n    Some(_) -> \"some\"\n  }\n}\n\npub fn flag(b: Bool) -> String {\n  match b {\n    _ -> \"any\"\n    True -> \"yes\"\n  }\n}\n";
    let value = check_project_value(&[("main.ifx", main)]);
    let diagnostics = &value["files"][0]["diagnostics"];
    assert_eq!(
        diagnostics[0],
        json!({
            "message": "this `match` does not cover `None`",
            "help": "add an arm `None -> ...`",
            "primary": {
                "message": "no arm matches `None`",
                "startLine": 2, "startColumn": 3, "endLine": 2, "endColumn": 10
            },
            "secondary": []
        }),
        "{value}"
    );
    assert_eq!(
        diagnostics[1]["message"],
        "this arm can never match: earlier arms cover every value it matches"
    );
    assert_eq!(diagnostics[1]["primary"]["startLine"], 10);
    assert_eq!(diagnostics[1]["secondary"][0]["startLine"], 9);
}

#[test]
fn check_project_rejects_malformed_requests() {
    let value: Value = serde_json::from_str(&check_project_json("{}")).expect("valid JSON");
    assert_eq!(value["files"], json!([]));
    assert!(
        value["error"]
            .as_str()
            .is_some_and(|e| e.starts_with("invalid request from the playground")),
        "{value}"
    );
}

// ----- run -------------------------------------------------------------------------------

fn run_value(files: &[(&str, &str)], entry: &str) -> Value {
    let files: Vec<Value> = files
        .iter()
        .map(|(name, source)| json!({ "name": name, "source": source }))
        .collect();
    let json = run_json(&Value::Array(files).to_string(), entry);
    serde_json::from_str(&json).expect("run_json returns valid JSON")
}

#[test]
fn run_collects_the_output() {
    let main = "pub fn main(system: System) -> Unit {\n  let console = system.console()\n  console.print(\"hello\")\n  console.print(\"world\")\n}\n";
    assert_eq!(
        run_value(&[("main.ifx", main)], "main.ifx"),
        json!({ "status": "ok", "output": "hello\nworld\n" })
    );
}

#[test]
fn run_resolves_imports_between_files() {
    let main = "import greeting\n\npub fn main(system: System) -> Unit {\n  let console = system.console()\n  console.print(greeting::hello(\"Ana\"))\n}\n";
    let greeting = "pub fn hello(name: String) -> String {\n  \"hello, {name}\"\n}\n";
    assert_eq!(
        run_value(
            &[("main.ifx", main), ("greeting.ifx", greeting)],
            "main.ifx"
        ),
        json!({ "status": "ok", "output": "hello, Ana\n" })
    );
}

#[test]
fn run_reports_compile_errors_with_their_file() {
    let main = "import greeting\n\npub fn main(system: System) -> Unit {\n  let console = system.console()\n  console.print(greeting::hello())\n}\n";
    let greeting = "pub fn hello() -> String {\n  missing\n}\n";
    let value = run_value(
        &[("main.ifx", main), ("greeting.ifx", greeting)],
        "main.ifx",
    );
    assert_eq!(value["status"], "compileError", "{value}");
    let diagnostic = &value["diagnostics"][0];
    assert_eq!(diagnostic["file"], "greeting.ifx", "{value}");
    assert!(diagnostic["message"].is_string());
    assert_eq!(diagnostic["primary"]["startLine"], 2, "{value}");
    assert_eq!(diagnostic["primary"]["startColumn"], 3, "{value}");
    assert!(diagnostic["secondary"].is_array());
}

#[test]
fn run_reports_syntax_errors_in_editor_coordinates() {
    let value = run_value(
        &[(
            "main.ifx",
            "pub fn main(system: System) -> Unit {\n  'a'\n}\n",
        )],
        "main.ifx",
    );
    assert_eq!(value["status"], "compileError", "{value}");
    assert_eq!(
        value["diagnostics"][0],
        json!({
            "file": "main.ifx",
            "message": "strings use double quotes",
            "help": "write \"a\"",
            "primary": {
                "message": "",
                "startLine": 2, "startColumn": 3, "endLine": 2, "endColumn": 6
            },
            "secondary": []
        })
    );
}

#[test]
fn run_reports_fatal_errors_with_output_and_location() {
    let main = "pub fn main(system: System) -> Unit {\n  let console = system.console()\n  console.print(\"before\")\n  console.print(divide(1, 0).toString())\n}\n\nfn divide(a: Int, b: Int) -> Int {\n  a / b\n}\n";
    let value = run_value(&[("main.ifx", main)], "main.ifx");
    assert_eq!(value["status"], "fatalError", "{value}");
    assert_eq!(value["output"], "before\n");
    assert_eq!(value["message"], "division by zero");
    assert_eq!(value["internal"], false);
    let location = &value["location"];
    assert_eq!(location["file"], "main.ifx", "{value}");
    assert_eq!(location["startLine"], 8, "{value}");
    assert_eq!(location["startColumn"], 3, "{value}");
}

/// `run_value` on a thread with a stack of only 256 KiB, far less than the browser's: deep
/// recursion must not use native stack at every level.
fn run_on_small_stack(main: &'static str) -> Value {
    std::thread::Builder::new()
        .stack_size(256 * 1024)
        .spawn(move || run_value(&[("main.ifx", main)], "main.ifx"))
        .expect("thread starts")
        .join()
        .expect("run does not crash")
}

#[test]
fn run_handles_deep_non_tail_recursion_without_native_stack() {
    let main = "pub fn main(system: System) -> Unit {\n  let console = system.console()\n  console.print(sum(1_000_000).toString())\n  console.print(viaMap(100_000, [1]).toString())\n}\n\nfn sum(n: Int) -> Int {\n  match n {\n    0 -> 0\n    _ -> n + sum(n - 1)\n  }\n}\n\nfn viaMap(n: Int, one: List(Int)) -> Int {\n  match n {\n    0 -> 0\n    _ -> one.map(fn(x) { x + viaMap(n - 1, one) }).fold(0, fn(a, b) { a + b })\n  }\n}\n";
    assert_eq!(
        run_on_small_stack(main),
        json!({ "status": "ok", "output": "500000500000\n100000\n" })
    );
}

#[test]
fn run_stops_recursion_past_the_limit_with_a_stack_overflow() {
    let main = "pub fn main(system: System) -> Unit {\n  let console = system.console()\n  console.print(\"before\")\n  console.print(sum(3_000_000).toString())\n}\n\nfn sum(n: Int) -> Int {\n  match n {\n    0 -> 0\n    _ -> n + sum(n - 1)\n  }\n}\n";
    let value = run_on_small_stack(main);
    assert_eq!(value["status"], "fatalError", "{value}");
    assert_eq!(value["message"], "stack overflow", "{value}");
    assert_eq!(value["output"], "before\n", "{value}");
    let location = &value["location"];
    assert_eq!(location["file"], "main.ifx", "{value}");
    assert_eq!(location["startLine"], 10, "{value}");
    assert_eq!(location["startColumn"], 14, "{value}");
    assert_eq!(location["endColumn"], 24, "{value}");
}

#[test]
fn run_rejects_malformed_requests() {
    let value: Value = serde_json::from_str(&run_json("not json", "main.ifx")).expect("valid JSON");
    assert_eq!(value["status"], "fatalError");
    assert_eq!(value["location"], Value::Null);
}

#[test]
fn run_reads_the_clock_with_millisecond_precision() {
    let main = "pub fn main(system: System) -> Unit {\n  let console = system.console()\n  let clock = system.clock()\n  let now = clock.now()\n  console.print(now.toString())\n  console.print(now.nanoseconds.toString())\n  console.print(clock.zone().name)\n}\n";
    let value = run_value(&[("main.ifx", main)], "main.ifx");
    assert_eq!(value["status"], "ok", "{value}");
    let output = value["output"].as_str().expect("output");
    let lines: Vec<&str> = output.lines().collect();
    let [text, nanoseconds, zone] = lines[..] else {
        panic!("three lines expected: {output}")
    };
    // Not the fixed clock of tests: a real, recent instant.
    assert!(text.ends_with('Z') && text.as_bytes()[10] == b'T', "{text}");
    assert!(text >= "2026-01-01T00:00:00Z", "{text}");
    assert!(nanoseconds.ends_with("000000"), "{nanoseconds}");
    assert!(!zone.is_empty());
}

#[test]
fn run_gives_the_playground_a_console_a_clock_and_nothing_else_of_the_world() {
    // The browser has no stdin, arguments or environment; files only live in memory, for the
    // length of the run (the host of the playground is a `BufferedHost` with the browser's clock).
    let main = "pub fn main(system: System) -> Unit {
  let console = system.console()
  let files = system.files()
  let env = system.env()
  console.print(console.readLine().withDefault(\"no input\"))
  console.print(env.args().length().toString())
  console.print(env.variable(\"HOME\").withDefault(\"no variable\"))
  console.print(files.read(\"note.txt\").toOption().withDefault(\"no file\"))
  match files.write(\"note.txt\", \"kept\") {
    Ok(_) -> console.print(\"written\")
    Err(reason) -> console.print(reason)
  }
  console.print(files.read(\"note.txt\").toOption().withDefault(\"no file\"))
}
";
    assert_eq!(
        run_value(&[("main.ifx", main)], "main.ifx"),
        json!({
            "status": "ok",
            "output": "no input\n0\nno variable\nno file\nwritten\nkept\n"
        })
    );
}

#[test]
fn format_returns_the_canonical_text() {
    let value: Value = serde_json::from_str(&format_json("fn f()->Int{1}")).expect("valid JSON");
    assert_eq!(
        value,
        json!({ "formatted": "fn f() -> Int {\n  1\n}\n", "diagnostics": [] })
    );
}

#[test]
fn format_refuses_text_with_syntax_errors() {
    let value: Value =
        serde_json::from_str(&format_json("fn f() -> Int {\n  (1\n}\n")).expect("valid JSON");
    assert_eq!(value["formatted"], Value::Null);
    assert_eq!(value["diagnostics"][0]["message"], "unclosed `(`");
}

#[test]
fn check_project_reports_formatting_errors() {
    let value = check_project_value(&[(
        "main.ifx",
        "pub fn main(system: System) -> Unit {\n   system.console().print(\"hi\")\n}\n",
    )]);
    let diagnostic = &value["files"][0]["diagnostics"][0];
    assert_eq!(diagnostic["message"], "expected 2 spaces of indentation");
    assert_eq!(
        diagnostic["primary"],
        json!({
            "message": "found 3 spaces",
            "startLine": 2, "startColumn": 1, "endLine": 2, "endColumn": 4
        })
    );
    assert!(
        diagnostic["help"]
            .as_str()
            .is_some_and(|help| help.ends_with("run `inflexible fmt` to format the file"))
    );
}

// ----- resources -------------------------------------------------------------------------

#[test]
fn run_reads_the_resources_of_the_project() {
    let main = "import resource\n\npub fn main(system: System) -> Unit {\n  let console = system.console()\n  let r = resource::load(\"config.yaml\")\n  match r.field(\"name\") {\n    Ok(name) -> console.print(name.toString().toOption().withDefault(\"?\"))\n    Err(e) -> console.print(e)\n  }\n}\n";
    assert_eq!(
        run_value(
            &[
                ("main.ifx", main),
                ("resources/config.yaml", "name: demo\n")
            ],
            "main.ifx"
        ),
        json!({ "status": "ok", "output": "demo\n" })
    );
}

#[test]
fn check_project_lists_the_resources_and_reports_errors_inside_them() {
    let main =
        "import resource\n\npub fn config() -> Resource {\n  resource::load(\"config.yaml\")\n}\n";
    assert_eq!(
        check_project_value(&[
            ("main.ifx", main),
            ("resources/config.yaml", "name: demo\n")
        ]),
        json!({
            "files": [
                { "file": "main.ifx", "diagnostics": [] },
                { "file": "resources/config.yaml", "diagnostics": [] },
            ],
            "error": null,
        })
    );
    let value = check_project_value(&[
        ("main.ifx", main),
        ("resources/config.yaml", "name: demo\nname: other\n"),
    ]);
    let main_errors = &value["files"][0]["diagnostics"];
    assert!(
        main_errors[0]["message"]
            .as_str()
            .is_some_and(|m| m.contains("is not valid YAML")),
        "{value}"
    );
    let yaml_errors = &value["files"][1]["diagnostics"];
    assert_eq!(yaml_errors[0]["message"], "duplicate key `name`", "{value}");
    assert_eq!(yaml_errors[0]["primary"]["startLine"], 2, "{value}");
    let missing = check_project_value(&[("main.ifx", main)]);
    assert!(
        missing["files"][0]["diagnostics"][0]["message"]
            .as_str()
            .is_some_and(|m| m.contains("not found")),
        "{missing}"
    );
}
