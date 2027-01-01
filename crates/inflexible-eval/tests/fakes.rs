//! The fake capabilities of tests (decision 0032) through `run_test`: what each one answers,
//! what it records, what it refuses, and that nothing reaches the host. The tests are the files
//! of `tests/fixtures/fakes`.

use std::collections::BTreeMap;

use inflexible_eval::{
    BufferedHost, RunOptions, Value, entry_module, load, public_functions, run_test,
};

const APP: &str = include_str!("fixtures/fakes/app.ifx");
const NET: &str = include_str!("fixtures/fakes/tests/netTest.ifx");
const WORLD: &str = include_str!("fixtures/fakes/tests/worldTest.ifx");

/// How a test ended: a pass, the message of a failed result, or the message of a fatal error.
#[derive(Debug, PartialEq)]
enum Ended {
    Passed,
    Failed(String),
    Fatal(String),
}

/// Runs every test of `tests` (the file `tests/fakesTest.ifx` of a project with `app.ifx`) on
/// one host and reports how each ended, by name.
fn run(tests: &str) -> (BTreeMap<String, Ended>, BufferedHost) {
    let sources = BTreeMap::from([
        ("app.ifx".to_string(), APP.to_string()),
        ("tests/fakesTest.ifx".to_string(), tests.to_string()),
    ]);
    let program = load("tests/fakesTest.ifx", &sources).unwrap_or_else(|errors| {
        let messages: Vec<String> = errors
            .iter()
            .flat_map(|file| file.diagnostics.iter().map(|d| d.message.clone()))
            .collect();
        panic!("unexpected errors: {messages:#?}")
    });
    let module = entry_module(&program);
    let mut host = BufferedHost::default();
    let mut ended = BTreeMap::new();
    for name in public_functions(&program, &module) {
        let result = run_test(&program, &module, &name, &mut host, &RunOptions::default());
        let outcome = match result {
            Err(fatal) => Ended::Fatal(fatal.message),
            Ok(value) => match value.as_result().expect("a Result") {
                Ok(_) => Ended::Passed,
                Err(Value::String(message)) => Ended::Failed(message.to_string()),
                Err(other) => Ended::Failed(other.show()),
            },
        };
        ended.insert(name, outcome);
    }
    (ended, host)
}

fn fatal(message: &str) -> Ended {
    Ended::Fatal(message.to_string())
}

fn failed(message: &str) -> Ended {
    Ended::Failed(message.to_string())
}

#[test]
fn net_gives_the_answer_of_the_matching_request() {
    let (results, host) = run(NET);
    for name in [
        "ok",
        "errorStatus",
        "failedConnection",
        "twiceNeedsTwoEntries",
        "badUrl",
        "bodyOfGet",
    ] {
        assert_eq!(results[name], Ended::Passed, "{name}");
    }
    assert_eq!(host.output, "");
}

#[test]
fn a_request_that_was_not_configured_is_a_fatal_error_of_the_test() {
    let (results, _) = run(NET);
    assert_eq!(
        results["otherCity"],
        fatal(
            "test::net: unexpected request\n  GET https://api.example.com/weather?city=Porto\n\
             expected one of these (none used yet):\n  GET https://api.example.com/weather?city=Lisbon"
        )
    );
    assert_eq!(
        results["thirdTime"],
        fatal(
            "test::net: unexpected request\n  GET https://api.example.com/weather?city=Lisbon\n\
             all 1 exchanges were already used"
        )
    );
    // The fake never hands the code under test an `Err` that it could swallow.
    assert!(matches!(results["afterAnError"], Ended::Fatal(_)));
}

#[test]
fn requests_match_only_when_equal_in_everything() {
    let (results, _) = run(NET);
    assert_eq!(
        results["headersCount"],
        fatal(
            "test::net: unexpected request\n  GET https://example.com\n\
             expected one of these (none used yet):\n  GET https://example.com with headers Accept: text/plain"
        )
    );
}

#[test]
fn an_exchange_never_used_fails_a_test_that_passed() {
    let (results, _) = run(NET);
    assert_eq!(
        results["unusedExchange"],
        failed(
            "test::net: 1 of 2 exchanges was never used: GET https://api.example.com/weather?city=Porto"
        )
    );
    // A test that returned `Err` keeps its own message.
    assert_eq!(
        results["ownMessageWins"],
        failed("expected Ok(\"x\"), found Ok(\"a\")")
    );
}

#[test]
fn console_files_env_clock_process_and_random_answer_from_their_lists() {
    let (results, host) = run(WORLD);
    for name in [
        "consoleLines",
        "fileContents",
        "environment",
        "clockValues",
        "randomNumbers",
        "twoFakesAreTwo",
        "processRuns",
        "helperGetsTheFake",
        "factsMayGoUnused",
    ] {
        assert_eq!(results[name], Ended::Passed, "{name}");
    }
    // Nothing reached the host: no output, no exit code.
    assert_eq!(
        (host.output.as_str(), host.errors.as_str(), host.exit_code),
        ("", "", 0)
    );
}

#[test]
fn unused_commands_and_numbers_fail_a_test_that_passed() {
    let (results, _) = run(WORLD);
    assert_eq!(
        results["unusedCommand"],
        failed("test::process: 1 of 1 commands was never used: git status")
    );
    assert_eq!(
        results["unusedNumbers"],
        failed(
            "test::random: 2 of 3 integers were never handed out: 2, 3\n\
             test::random: 1 of 1 floats was never handed out: 0.5"
        )
    );
}

#[test]
fn random_numbers_are_checked() {
    let (results, _) = run(WORLD);
    let message = |name: &str| match &results[name] {
        Ended::Fatal(message) => message.clone(),
        other => panic!("{name}: {other:?}"),
    };
    assert_eq!(
        message("outOfRange"),
        "test::random: random.int(1, 7) was given 9, the 1st integer configured, which it could never return (it gives 1 up to 6)"
    );
    assert_eq!(
        message("ranOut"),
        "test::random: random.int was called a 3rd time, but only 2 integers were configured"
    );
    assert_eq!(
        message("floatRanOut"),
        "test::random: random.float was called a 1st time, but no floats were configured"
    );
    assert_eq!(
        message("floatOutOfRange"),
        "test::random: random.float was given 1.0, the 1st float configured, which it could never return (it gives 0.0 up to, but not including, 1.0)"
    );
    assert!(message("emptyRangeStaysFatal").starts_with("empty range: random.int(5, 5)"));
}

#[test]
fn duplicates_and_unconfigured_commands_are_fatal() {
    let (results, _) = run(WORLD);
    assert_eq!(
        results["samePath"],
        fatal("test::files: the path \"notes.txt\" is configured twice")
    );
    assert_eq!(
        results["sameVariable"],
        fatal("test::env: the variable \"A\" is configured twice")
    );
    assert_eq!(
        results["badExitCode"],
        fatal("exit code must be between 0 and 255, found 256")
    );
    assert_eq!(
        results["commandNobodyConfigured"],
        fatal(
            "test::process: unexpected command\n  ls\nnothing was configured: the list of commands is empty"
        )
    );
}
