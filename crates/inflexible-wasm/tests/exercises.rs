//! Checks the playground exercises in `exercises/` (decision 0025), so that one cannot go stale
//! silently as the language changes.
//!
//! `exercises/index.json` lists the exercises in the order the playground shows them. Each one
//! is a folder with `statement.html`, `starter.ifx`, `tests.ifx`, `solution.ifx` and
//! `hints.html`. The playground, and this test, build a project from the person's file and the
//! tests: `<module>.ifx` (the starter or the solution; `module` is a field of the index) and
//! `tests/<module>Test.ifx`. For every exercise:
//!
//! - the solution compiles, is canonically formatted and passes every test;
//! - the starter compiles, is canonically formatted and fails at least one test;
//! - the tests have visible and hidden cases (names that start with `hidden`), each with a
//!   comment that says what it calls.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use inflexible_wasm::test_run::{TestCase, TestReport, run_tests};
use inflexible_wasm::{ProjectFile, check_project};

/// The difficulties, from the easiest, as they are written in the index.
const DIFFICULTIES: [&str; 4] = ["warmUp", "easy", "medium", "hard"];

/// How many exercises the first set has (decision 0025).
const EXERCISE_COUNT: usize = 20;

struct Exercise {
    id: String,
    module: String,
    title: String,
    difficulty: String,
    topic: String,
}

fn exercises_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../exercises")
}

fn read(id: &str, file: &str) -> String {
    let path = exercises_root().join(id).join(file);
    std::fs::read_to_string(&path).unwrap_or_else(|_| panic!("{} cannot be read", path.display()))
}

fn listed() -> Vec<Exercise> {
    let text =
        std::fs::read_to_string(exercises_root().join("index.json")).expect("exercises/index.json");
    let index: serde_json::Value = serde_json::from_str(&text).expect("index.json is JSON");
    let field = |value: &serde_json::Value, name: &str| -> String {
        value[name]
            .as_str()
            .filter(|text| !text.is_empty())
            .unwrap_or_else(|| panic!("index.json: missing string `{name}` in {value}"))
            .to_string()
    };
    index["exercises"]
        .as_array()
        .expect("index.json: `exercises` is an array")
        .iter()
        .map(|exercise| Exercise {
            id: field(exercise, "id"),
            module: field(exercise, "module"),
            title: field(exercise, "title"),
            difficulty: field(exercise, "difficulty"),
            topic: field(exercise, "topic"),
        })
        .collect()
}

/// The two files of the project that tests one exercise, with `source` as the person's file.
fn project(exercise: &Exercise, source: String) -> Vec<ProjectFile> {
    vec![
        ProjectFile {
            name: format!("{}.ifx", exercise.module),
            source,
        },
        ProjectFile {
            name: format!("tests/{}Test.ifx", exercise.module),
            source: read(&exercise.id, "tests.ifx"),
        },
    ]
}

/// Every problem the project has, including formatting: nothing is allowed.
fn problems(exercise: &Exercise, which: &str, files: Vec<ProjectFile>) -> Vec<String> {
    let result = check_project(files);
    assert_eq!(result.error, None);
    result
        .files
        .iter()
        .flat_map(|file| {
            file.diagnostics.iter().map(|diagnostic| {
                format!(
                    "{}/{which} ({}): {}",
                    exercise.id, file.file, diagnostic.message
                )
            })
        })
        .collect()
}

fn cases(exercise: &Exercise, source: String) -> Vec<TestCase> {
    let entry = format!("tests/{}Test.ifx", exercise.module);
    match run_tests(project(exercise, source), &entry) {
        TestReport::Ok { cases } => cases,
        TestReport::CompileError { diagnostics } => {
            let messages: Vec<_> = diagnostics
                .iter()
                .map(|d| format!("{}: {}", d.file, d.diagnostic.message))
                .collect();
            panic!("{} does not compile:\n{}", exercise.id, messages.join("\n"))
        }
        TestReport::Invalid { message } => panic!("{}: {message}", exercise.id),
    }
}

#[test]
fn the_index_lists_exactly_the_exercise_folders_in_order_of_difficulty() {
    let exercises = listed();
    assert_eq!(exercises.len(), EXERCISE_COUNT);

    let ids: BTreeSet<&str> = exercises.iter().map(|e| e.id.as_str()).collect();
    assert_eq!(ids.len(), exercises.len(), "duplicate ids in index.json");
    let modules: BTreeSet<&str> = exercises.iter().map(|e| e.module.as_str()).collect();
    assert_eq!(
        modules.len(),
        exercises.len(),
        "two exercises share a module"
    );
    let titles: BTreeSet<&str> = exercises.iter().map(|e| e.title.as_str()).collect();
    assert_eq!(titles.len(), exercises.len(), "two exercises share a title");

    let on_disk: BTreeSet<String> = std::fs::read_dir(exercises_root())
        .expect("exercises folder")
        .map(|entry| entry.expect("entry").path())
        .filter(|path| path.is_dir())
        .map(|path| {
            path.file_name()
                .expect("name")
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    let listed: BTreeSet<String> = exercises.iter().map(|e| e.id.clone()).collect();
    assert_eq!(on_disk, listed, "folders and index.json differ");

    let rank = |difficulty: &str| {
        DIFFICULTIES
            .iter()
            .position(|known| *known == difficulty)
            .unwrap_or_else(|| panic!("unknown difficulty `{difficulty}`"))
    };
    let ranks: Vec<usize> = exercises.iter().map(|e| rank(&e.difficulty)).collect();
    assert!(
        ranks.windows(2).all(|pair| pair[0] <= pair[1]),
        "index.json is not ordered by difficulty"
    );
    for difficulty in DIFFICULTIES {
        assert!(
            exercises.iter().any(|e| e.difficulty == difficulty),
            "no exercise is {difficulty}"
        );
    }

    for exercise in &exercises {
        assert!(!exercise.topic.is_empty());
        let is_name = |text: &str| {
            text.starts_with(|c: char| c.is_ascii_lowercase())
                && text.chars().all(|c| c.is_ascii_alphanumeric())
        };
        assert!(is_name(&exercise.id), "`{}` is not camelCase", exercise.id);
        assert!(
            is_name(&exercise.module),
            "`{}` is not camelCase",
            exercise.module
        );
    }
}

#[test]
fn every_exercise_has_its_files_and_one_to_three_hints() {
    for exercise in listed() {
        let id = &exercise.id;
        for file in ["statement.html", "starter.ifx", "tests.ifx", "solution.ifx"] {
            assert!(!read(id, file).trim().is_empty(), "{id}/{file} is empty");
        }
        let hints = read(id, "hints.html").matches("<li>").count();
        assert!((1..=3).contains(&hints), "{id} has {hints} hints");
        let statement = read(id, "statement.html");
        assert!(
            statement.contains("<h2>Examples</h2>"),
            "{id} has no examples"
        );
    }
}

#[test]
fn every_solution_compiles_and_passes_all_its_tests() {
    for exercise in listed() {
        let source = read(&exercise.id, "solution.ifx");
        let found = problems(
            &exercise,
            "solution.ifx",
            project(&exercise, source.clone()),
        );
        assert!(found.is_empty(), "{}", found.join("\n"));

        let cases = cases(&exercise, source);
        for case in &cases {
            assert!(
                case.passed,
                "{}: {} failed: expected {:?}, found {:?}, message {:?}",
                exercise.id, case.name, case.expected, case.actual, case.message
            );
        }
        let hidden = cases.iter().filter(|case| case.hidden).count();
        let visible = cases.len() - hidden;
        assert!(
            hidden >= 3,
            "{} has only {hidden} hidden cases",
            exercise.id
        );
        assert!(
            visible >= 2,
            "{} has only {visible} visible cases",
            exercise.id
        );
        let names: BTreeSet<&str> = cases.iter().map(|case| case.name.as_str()).collect();
        assert_eq!(
            names.len(),
            cases.len(),
            "{} repeats a test name",
            exercise.id
        );
        for case in &cases {
            assert!(
                case.call.is_some(),
                "{}: {} has no comment saying what it calls",
                exercise.id,
                case.name
            );
        }
    }
}

#[test]
fn every_starter_compiles_and_fails_a_test() {
    for exercise in listed() {
        let source = read(&exercise.id, "starter.ifx");
        let found = problems(&exercise, "starter.ifx", project(&exercise, source.clone()));
        assert!(found.is_empty(), "{}", found.join("\n"));

        let cases = cases(&exercise, source);
        assert!(
            cases.iter().any(|case| !case.passed),
            "the starter of {} passes every test",
            exercise.id
        );
        // A starter that never ends would skip the cases after it: a person would see nothing.
        assert!(
            cases.iter().all(|case| case
                .message
                .as_deref()
                .is_none_or(|message| !message.starts_with("not run"))),
            "the starter of {} runs into the step limit",
            exercise.id
        );
    }
}
