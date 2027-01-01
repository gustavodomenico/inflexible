use super::*;
use serde_json::{Value as Json, json};

const MODULE: &str = "\
pub fn double(n: Int) -> Int {
  n * 2
}
";

const TESTS: &str = "\
import doubling

// doubling::double(21)
pub fn doubleOfTwentyOne() -> Result(Unit, String) {
  test::equal(doubling::double(21), 42)
}

// doubling::double(-4)
pub fn hiddenNegative() -> Result(Unit, String) {
  test::equal(doubling::double(-4), -9)
}

pub fn aSecondVisibleOne() -> Result(Unit, String) {
  test::equal(doubling::double(0), 0)
}
";

fn files(module: &str, tests: &str) -> String {
    json!([
        { "name": "doubling.ifx", "source": module },
        { "name": "tests/doublingTest.ifx", "source": tests },
    ])
    .to_string()
}

fn report(module: &str, tests: &str) -> Json {
    let text = run_tests_json(&files(module, tests), "tests/doublingTest.ifx");
    serde_json::from_str(&text).expect("a JSON report")
}

#[test]
fn reports_each_case_in_file_order_with_its_call_and_hidden_mark() {
    let value = report(MODULE, TESTS);
    assert_eq!(value["status"], "ok", "{value}");
    assert_eq!(
        value["cases"],
        json!([
            {
                "name": "doubleOfTwentyOne", "hidden": false,
                "call": "doubling::double(21)", "passed": true,
                "expected": null, "actual": null, "message": null
            },
            {
                "name": "hiddenNegative", "hidden": true,
                "call": "doubling::double(-4)", "passed": false,
                "expected": "-9", "actual": "-8", "message": null
            },
            {
                "name": "aSecondVisibleOne", "hidden": false,
                "call": null, "passed": true,
                "expected": null, "actual": null, "message": null
            },
        ])
    );
}

#[test]
fn a_wrong_solution_fails_with_expected_and_actual() {
    let wrong = "pub fn double(n: Int) -> Int {\n  n + 1\n}\n";
    let value = report(wrong, TESTS);
    let cases = value["cases"].as_array().expect("cases");
    assert_eq!(cases[0]["passed"], false);
    assert_eq!(cases[0]["expected"], "42");
    assert_eq!(cases[0]["actual"], "22");
    assert_eq!(cases[2]["passed"], false);
}

#[test]
fn a_message_from_the_test_itself_is_kept() {
    let tests = "\
import doubling

pub fn refuses() -> Result(Unit, String) {
  let n = doubling::double(1)
  Err(\"no good: {n}\")
}
";
    let value = report(MODULE, tests);
    // The interpolation calls `int::toString`, which needs no import; `doubling` is used by
    // `doubling::double`.
    assert_eq!(value["cases"][0]["message"], "no good: 2", "{value}");
    assert_eq!(value["cases"][0]["expected"], Json::Null);
}

/// The project of a CLI fixture (`crates/inflexible-cli/tests/fixtures/<name>`): the module
/// `app.ifx` and one test file, so the browser runs the very files the CLI runs.
fn fixture_report(app: &str, tests_name: &str, tests: &str) -> Json {
    let files = json!([
        { "name": "app.ifx", "source": app },
        { "name": format!("tests/{tests_name}.ifx"), "source": tests },
    ])
    .to_string();
    let text = run_tests_json(&files, &format!("tests/{tests_name}.ifx"));
    serde_json::from_str(&text).expect("a JSON report")
}

#[test]
fn the_same_fakes_give_the_same_results_as_the_cli() {
    // Decision 0032: the fakes are part of the interpreter, so the test of the CLI fixture
    // `testFakes` passes here too, case for case (`test_builds_the_fake_capabilities_it_uses`
    // in `inflexible-cli` lists the same names).
    let value = fixture_report(
        include_str!("../../../inflexible-cli/tests/fixtures/testFakes/app.ifx"),
        "fakesTest",
        include_str!("../../../inflexible-cli/tests/fixtures/testFakes/tests/fakesTest.ifx"),
    );
    assert_eq!(value["status"], "ok", "{value}");
    let mut cases: Vec<(&str, bool)> = value["cases"]
        .as_array()
        .expect("cases")
        .iter()
        .map(|case| {
            (
                case["name"].as_str().expect("a name"),
                case["passed"].as_bool().expect("a flag"),
            )
        })
        .collect();
    cases.sort();
    let expected = [
        "clockSaysWhatItWasTold",
        "consoleGivesItsLines",
        "envIsExactlyWhatWasConfigured",
        "filesAreTheOnesConfigured",
        "netAnswersTheRequest",
        "netChecksTheRequestFirst",
        "netPassesOnFailedConnection",
        "printedLinesAreKeptApart",
        "processRunsWhatWasConfigured",
        "randomHandsOutTheNumbers",
    ];
    assert_eq!(
        cases,
        expected
            .iter()
            .map(|name| (*name, true))
            .collect::<Vec<_>>(),
        "{value}"
    );
}

#[test]
fn the_same_failures_are_reported_as_in_the_cli() {
    let value = fixture_report(
        include_str!("../../../inflexible-cli/tests/fixtures/failingFakes/app.ifx"),
        "failingTest",
        include_str!("../../../inflexible-cli/tests/fixtures/failingFakes/tests/failingTest.ifx"),
    );
    assert_eq!(value["status"], "ok", "{value}");
    let message = |name: &str| -> String {
        let case = value["cases"]
            .as_array()
            .expect("cases")
            .iter()
            .find(|case| case["name"] == name)
            .unwrap_or_else(|| panic!("no case {name}: {value}"));
        assert_eq!(case["passed"], false, "{name}: {value}");
        case["message"].as_str().unwrap_or_default().to_string()
    };
    // A call that was not configured is a fatal error of the test; the location goes after the
    // first line of the message.
    assert_eq!(
        message("unexpectedRequest"),
        "fatal error: test::net: unexpected request (line 3 of app.ifx)\n  \
         GET https://example.com/b\nexpected one of these (none used yet):\n  \
         GET https://example.com/a"
    );
    assert_eq!(
        message("unusedExchange"),
        "test::net: 1 of 2 exchanges was never used: GET https://example.com/b"
    );
    assert!(
        message("randomRunsOut").starts_with(
            "fatal error: test::random: random.int was called a 2nd time, but only 1 integer was configured"
        )
    );
    assert!(message("randomOutOfRange").contains("was given 9, the 1st integer configured"));
    assert!(message("duplicatePath").contains("the path \"a.txt\" is configured twice"));
    let failed = &value["cases"]
        .as_array()
        .expect("cases")
        .iter()
        .find(|case| case["name"] == "failedTestKeepsItsOwnMessage")
        .expect("a case");
    assert_eq!(failed["expected"], "Ok(404)");
    assert_eq!(failed["actual"], "Ok(200)");
}

#[test]
fn a_test_that_asks_for_a_capability_does_not_compile() {
    let tests = "\
pub fn asksForConsole(console: Console) -> Result(Unit, String) {
  test::equal(console.readLine(), None)
}
";
    let value = report(MODULE, tests);
    assert_eq!(value["status"], "compileError", "{value}");
    let diagnostic = &value["diagnostics"][0];
    assert!(
        diagnostic["message"]
            .as_str()
            .expect("a message")
            .contains("asks for the capability `Console` as a parameter"),
        "{value}"
    );
}

#[test]
fn compile_errors_in_the_module_are_reported_with_their_file() {
    let value = report("pub fn double(n: Int) -> Int {\n  n + \"a\"\n}\n", TESTS);
    assert_eq!(value["status"], "compileError", "{value}");
    assert_eq!(value["diagnostics"][0]["file"], "doubling.ifx");
}

#[test]
fn an_endless_loop_fails_the_test_and_skips_the_rest() {
    let endless = "\
pub fn double(n: Int) -> Int {
  spin(n)
}

fn spin(n: Int) -> Int {
  spin(n + 1)
}
";
    let files: Vec<ProjectFile> = serde_json::from_str(&files(endless, TESTS)).expect("files");
    let value = serde_json::to_value(run_tests_with_limit(
        files,
        "tests/doublingTest.ifx",
        50_000,
    ))
    .expect("a report");
    assert_eq!(value["status"], "ok", "{value}");
    let cases = value["cases"].as_array().expect("cases");
    assert_eq!(cases.len(), 3);
    assert_eq!(cases[0]["passed"], false);
    let message = cases[0]["message"].as_str().expect("a message");
    assert!(
        message.starts_with("fatal error: the program ran too long"),
        "{message}"
    );
    for case in &cases[1..] {
        assert_eq!(case["passed"], false);
        assert_eq!(case["message"], "not run: an earlier test ran too long");
    }
}

#[test]
fn a_fatal_error_fails_only_its_test() {
    let divides = "pub fn double(n: Int) -> Int {\n  n / 0\n}\n";
    let value = report(divides, TESTS);
    let cases = value["cases"].as_array().expect("cases");
    assert_eq!(cases.len(), 3);
    assert!(
        cases[0]["message"]
            .as_str()
            .expect("a message")
            .starts_with("fatal error: division by zero"),
        "{value}"
    );
}

#[test]
fn an_invalid_request_is_reported() {
    let value: Json = serde_json::from_str(&run_tests_json("nope", "x.ifx")).expect("JSON");
    assert_eq!(value["status"], "invalid");
}

#[test]
fn expectations_split_outside_strings_only() {
    assert_eq!(
        split_expectation("expected 3, found 4"),
        Some(("3".to_string(), "4".to_string()))
    );
    assert_eq!(
        split_expectation(r#"expected "a, found b", found "c, found d""#),
        Some((r#""a, found b""#.to_string(), r#""c, found d""#.to_string()))
    );
    assert_eq!(
        split_expectation(r#"expected "a\", found ", found 1"#),
        Some((r#""a\", found ""#.to_string(), "1".to_string()))
    );
    assert_eq!(split_expectation("something else"), None);
}

/// The files of `examples/testing/fakes` (read from disk, so the test follows the example) and
/// a second test file that has a name starting with `hidden` and a failing test.
fn fakes_example_with_two_test_files() -> Vec<ProjectFile> {
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/testing/fakes");
    let read = |name: &str| ProjectFile {
        name: name.to_string(),
        source: std::fs::read_to_string(root.join(name)).expect("an example file"),
    };
    vec![
        read("main.ifx"),
        read("weather.ifx"),
        read("tests/weatherTest.ifx"),
        ProjectFile {
            name: "tests/anotherTest.ifx".to_string(),
            source: "\
pub fn hiddenButShown() -> Result(Unit, String) {
  test::equal(1 + 1, 3)
}

pub fn alsoPasses() -> Result(Unit, String) {
  test::equal(1 + 1, 2)
}
"
            .to_string(),
        },
    ]
}

#[test]
fn a_project_runs_every_test_file_in_path_order_like_the_cli() {
    let files = fakes_example_with_two_test_files();
    let TestReport::Ok { cases } = run_project_tests(files) else {
        panic!("the project compiles");
    };
    let summary: Vec<(&str, bool)> = cases
        .iter()
        .map(|case| (case.name.as_str(), case.passed))
        .collect();
    // `inflexible test` runs tests/anotherTest.ifx, then tests/weatherTest.ifx (sorted paths),
    // each file's tests in the order they are written.
    assert_eq!(
        summary,
        [
            ("hiddenButShown", false),
            ("alsoPasses", true),
            ("readsTheForecast", true),
            ("reportsAnErrorStatus", true),
            ("passesOnFailedConnection", true),
            ("printsTheForecast", true),
            ("printsTheReasonAsAnError", true),
        ]
    );
    // The examples have no hidden cases, whatever a name starts with.
    assert!(cases.iter().all(|case| !case.hidden));
    let failed = &cases[0];
    assert_eq!(failed.expected.as_deref(), Some("3"));
    assert_eq!(failed.actual.as_deref(), Some("2"));

    // The same cases as running each file on its own.
    let mut separately = Vec::new();
    for entry in ["tests/anotherTest.ifx", "tests/weatherTest.ifx"] {
        let TestReport::Ok { cases } = run_tests(fakes_example_with_two_test_files(), entry) else {
            panic!("{entry} compiles");
        };
        separately.extend(cases.into_iter().map(|case| (case.name, case.passed)));
    }
    let together: Vec<(String, bool)> = cases
        .into_iter()
        .map(|case| (case.name, case.passed))
        .collect();
    assert_eq!(together, separately);
}

#[test]
fn a_project_with_a_broken_test_file_reports_the_errors_and_no_cases() {
    let mut files = fakes_example_with_two_test_files();
    files[3].source = "pub fn broken() -> Result(Unit, String) {\n  1 + \"a\"\n}\n".to_string();
    let TestReport::CompileError { diagnostics } = run_project_tests(files) else {
        panic!("a test file does not compile");
    };
    assert!(
        diagnostics
            .iter()
            .all(|d| d.file == "tests/anotherTest.ifx")
    );
    assert!(!diagnostics.is_empty());
}

#[test]
fn a_project_without_test_files_is_invalid() {
    let files = vec![ProjectFile {
        name: "main.ifx".to_string(),
        source: "pub fn main(console: Console) -> Unit {\n  console.print(\"hi\")\n}\n".to_string(),
    }];
    assert!(matches!(
        run_project_tests(files),
        TestReport::Invalid { .. }
    ));
}
