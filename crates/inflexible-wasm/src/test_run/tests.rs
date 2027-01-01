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

#[test]
fn tests_get_a_fixed_seed_and_cannot_run_programs() {
    // Decision 0030: the same numbers in every run, and no other program, so a test never
    // depends on the machine it runs on.
    let tests = "\
import doubling

pub fn theSeedIsFixed(random: Random) -> Result(Unit, String) {
  test::equal([random.int(1, 7), random.int(1, 7), random.int(1, 7)], [5, 3, 1])
}

pub fn programsCannotBeRun(console: Console, process: Process) -> Result(Unit, String) {
  console.printError(\"about to run\")
  process.setExitCode(doubling::double(2))
  match process.run(\"ls\", []) {
    Ok(_) -> Err(\"ls ran\")
    Err(reason) -> test::equal(reason, \"cannot run ls: tests cannot run other programs\")
  }
}
";
    let value = report(MODULE, tests);
    assert_eq!(value["status"], "ok", "{value}");
    assert_eq!(value["cases"][0]["passed"], true, "{value}");
    assert_eq!(value["cases"][1]["passed"], true, "{value}");
}

#[test]
fn tests_cannot_use_the_network() {
    // Decision 0031: no request leaves a test, in the browser as in the CLI.
    let tests = "\
import doubling

pub fn requestsAreRefused(net: Net) -> Result(Unit, String) {
  let request = httpRequest::HttpRequest(
    method: httpMethod::Get,
    url: \"https://example.com/{doubling::double(2)}\",
    headers: [],
    body: \"\",
  )
  match net.send(request) {
    Ok(_) -> Err(\"the request was sent\")
    Err(reason) -> test::equal(
      reason,
      \"cannot send GET https://example.com/4: tests cannot use the network\",
    )
  }
}
";
    let value = report(MODULE, tests);
    assert_eq!(value["status"], "ok", "{value}");
    assert_eq!(value["cases"][0]["passed"], true, "{value}");
}

#[test]
fn tests_get_the_capabilities_they_ask_for() {
    // A test asks for capabilities like `main` does (decision 0029): here the fixed clock, a
    // console with no input whose output is kept, and files in memory.
    let tests = "\
import doubling

pub fn theClockIsFixed(clock: Clock) -> Result(Unit, String) {
  test::equal(clock.now().toString(), \"2000-01-01T00:00:00Z\")
}

pub fn theConsoleHasNoInput(console: Console) -> Result(Unit, String) {
  console.print(\"twice {doubling::double(2)}\")
  test::equal(console.readLine(), None)
}

pub fn severalInTheirOrder(console: Console, files: Files, clock: Clock) -> Result(Unit, String) {
  console.print(clock.zone().name)
  test::equal(files.read(\"missing.txt\").toOption(), None)
}
";
    let value = report(MODULE, tests);
    assert_eq!(value["status"], "ok", "{value}");
    let passed: Vec<&Json> = value["cases"]
        .as_array()
        .expect("cases")
        .iter()
        .map(|case| &case["passed"])
        .collect();
    assert_eq!(
        passed,
        [&json!(true), &json!(true), &json!(true)],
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
