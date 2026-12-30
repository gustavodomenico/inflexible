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
        check_value("import io\nimport io\n"),
        json!({
            "diagnostics": [{
                "message": "`io` is imported twice",
                "help": "remove this line",
                "primary": {
                    "message": "repeated import",
                    "startLine": 2, "startColumn": 1, "endLine": 2, "endColumn": 10
                },
                "secondary": [{
                    "message": "first imported here",
                    "startLine": 1, "startColumn": 1, "endLine": 1, "endColumn": 10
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
    let main =
        "import io\n\npub fn main() -> Unit {\n  io::print(\"hello\")\n  io::print(\"world\")\n}\n";
    assert_eq!(
        run_value(&[("main.ifx", main)], "main.ifx"),
        json!({ "status": "ok", "output": "hello\nworld\n" })
    );
}

#[test]
fn run_resolves_imports_between_files() {
    let main = "import greeting\nimport io\n\npub fn main() -> Unit {\n  io::print(greeting::hello(\"Ana\"))\n}\n";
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
    let main = "import greeting\nimport io\n\npub fn main() -> Unit {\n  io::print(greeting::hello())\n}\n";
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
        &[("main.ifx", "pub fn main() -> Unit {\n  'a'\n}\n")],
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
    let main = "import io\n\npub fn main() -> Unit {\n  io::print(\"before\")\n  io::print(divide(1, 0).toString())\n}\n\nfn divide(a: Int, b: Int) -> Int {\n  a / b\n}\n";
    let value = run_value(&[("main.ifx", main)], "main.ifx");
    assert_eq!(value["status"], "fatalError", "{value}");
    assert_eq!(value["output"], "before\n");
    assert_eq!(value["message"], "division by zero");
    assert_eq!(value["internal"], false);
    let location = &value["location"];
    assert_eq!(location["file"], "main.ifx", "{value}");
    assert_eq!(location["startLine"], 9, "{value}");
    assert_eq!(location["startColumn"], 3, "{value}");
}

#[test]
fn run_stops_deep_recursion_with_a_stack_overflow() {
    let main = "import io\n\npub fn main() -> Unit {\n  io::print(sum(1_000_000).toString())\n}\n\nfn sum(n: Int) -> Int {\n  match n {\n    0 -> 0\n    _ -> n + sum(n - 1)\n  }\n}\n";
    // The test thread's default stack is smaller than the one configured for WebAssembly.
    let value = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(move || run_value(&[("main.ifx", main)], "main.ifx"))
        .expect("thread starts")
        .join()
        .expect("run does not panic");
    assert_eq!(value["status"], "fatalError", "{value}");
    assert_eq!(value["message"], "stack overflow", "{value}");
}

#[test]
fn run_rejects_malformed_requests() {
    let value: Value = serde_json::from_str(&run_json("not json", "main.ifx")).expect("valid JSON");
    assert_eq!(value["status"], "fatalError");
    assert_eq!(value["location"], Value::Null);
}
