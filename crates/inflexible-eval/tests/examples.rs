//! Runs the programs in `examples/` with an in-memory host.

use std::collections::BTreeMap;
use std::path::Path;

use inflexible_eval::{
    BufferedHost, Program, RunOptions, SourceProvider, Value, call_function, entry_module, load,
    public_functions, run_main,
};

/// Reads files from the `examples/` folder of the repository.
struct Examples;

impl SourceProvider for Examples {
    fn read(&self, path: &str) -> Option<String> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
        std::fs::read_to_string(root.join(path)).ok()
    }
}

fn load_example(entry: &str) -> Program {
    load(entry, &Examples).unwrap_or_else(|errors| {
        let messages: Vec<String> = errors
            .iter()
            .flat_map(|file| {
                file.diagnostics
                    .iter()
                    .map(move |d| format!("{}: {}", file.source.name(), d.message))
            })
            .collect();
        panic!("{entry} has errors:\n{}", messages.join("\n"))
    })
}

/// Runs `main` of an example and returns what it printed.
fn run(entry: &str) -> String {
    let program = load_example(entry);
    let mut host = BufferedHost::default();
    if let Err(fatal) = run_main(&program, &mut host, &RunOptions::default()) {
        panic!("{entry} failed: {fatal:?}");
    }
    host.output
}

#[test]
fn fib() {
    assert_eq!(run("fib.ifx"), "55\n");
}

#[test]
fn fizz_buzz() {
    let expected: String = (1..16)
        .map(|n| match (n % 3, n % 5) {
            (0, 0) => "FizzBuzz\n".to_string(),
            (0, _) => "Fizz\n".to_string(),
            (_, 0) => "Buzz\n".to_string(),
            _ => format!("{n}\n"),
        })
        .collect();
    assert_eq!(run("fizzBuzz.ifx"), expected);
}

#[test]
fn shapes() {
    assert_eq!(
        run("shapes.ifx"),
        "circle\nrectangle\ntotal area: 9.141592653589793\n"
    );
}

#[test]
fn users() {
    assert_eq!(
        run("main.ifx"),
        "ana@email.com\n\
         Bia has no email\n\
         error: invalid age: \"abc\" is not an integer\n\
         error: empty name\n"
    );
}

#[test]
fn user_tests_pass() {
    let program = load_example("tests/userTest.ifx");
    let module = entry_module(&program);
    assert_eq!(module, "tests::userTest");
    let tests = public_functions(&program, &module);
    assert_eq!(tests, ["createsValidUser", "rejectsNegativeAge"]);
    for test in tests {
        let mut host = BufferedHost::default();
        let result = call_function(
            &program,
            &module,
            &test,
            Vec::new(),
            &mut host,
            &RunOptions::default(),
        );
        assert_eq!(result, Ok(Value::ok(Value::unit())), "{test}");
    }
}

#[test]
fn every_example_loads() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let mut entries = BTreeMap::new();
    for entry in std::fs::read_dir(&root).expect("examples folder") {
        let path = entry.expect("entry").path();
        if path.extension().is_some_and(|ext| ext == "ifx") {
            let name = path
                .file_name()
                .expect("name")
                .to_string_lossy()
                .to_string();
            entries.insert(name, ());
        }
    }
    assert!(entries.len() >= 6);
    for name in entries.keys() {
        load_example(name);
    }
}
