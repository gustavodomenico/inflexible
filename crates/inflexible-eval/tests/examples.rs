//! Runs the programs in `examples/` with an in-memory host.
//!
//! The examples are data: `examples/index.json` lists them, each one is a project folder
//! `examples/<category>/<example>/` with `main.ifx`, its expected stdout in `output.txt` and
//! optionally a `tests/` folder. Adding an example needs no change here.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use inflexible_eval::{
    BufferedHost, Program, RunOptions, SourceProvider, Value, call_function, capabilities,
    entry_module, load, public_functions, run_main,
};

fn examples_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples")
}

/// Reads files from one example folder, which is the root of its project.
struct Example {
    root: PathBuf,
}

impl SourceProvider for Example {
    fn read(&self, path: &str) -> Option<String> {
        std::fs::read_to_string(self.root.join(path)).ok()
    }
}

/// The ids (`<category>/<example>`) listed in `examples/index.json`, in order.
fn listed_examples() -> Vec<String> {
    let path = examples_root().join("index.json");
    let text = std::fs::read_to_string(&path).expect("examples/index.json");
    let index: serde_json::Value = serde_json::from_str(&text).expect("index.json is JSON");
    let field = |value: &serde_json::Value, name: &str| -> String {
        value[name]
            .as_str()
            .unwrap_or_else(|| panic!("index.json: missing string `{name}` in {value}"))
            .to_string()
    };
    let categories = index["categories"]
        .as_array()
        .expect("index.json: `categories` is an array");
    let mut ids = Vec::new();
    for category in categories {
        let category_id = field(category, "id");
        field(category, "title");
        let examples = category["examples"]
            .as_array()
            .unwrap_or_else(|| panic!("index.json: `examples` of {category_id} is an array"));
        for example in examples {
            field(example, "title");
            ids.push(format!("{category_id}/{}", field(example, "id")));
        }
    }
    ids
}

fn load_file(id: &str, entry: &str) -> Program {
    let provider = Example {
        root: examples_root().join(id),
    };
    load(entry, &provider).unwrap_or_else(|errors| {
        let messages: Vec<String> = errors
            .iter()
            .flat_map(|file| {
                file.diagnostics
                    .iter()
                    .map(move |d| format!("{}: {}", file.source.name(), d.message))
            })
            .collect();
        panic!("{id}/{entry} has errors:\n{}", messages.join("\n"))
    })
}

/// Every `.ifx` file under `folder`, relative to `root`, with `/` separators.
fn ifx_files(root: &Path, folder: &Path, found: &mut Vec<String>) {
    for entry in std::fs::read_dir(folder).expect("readable folder") {
        let path = entry.expect("entry").path();
        if path.is_dir() {
            ifx_files(root, &path, found);
        } else if path.extension().is_some_and(|ext| ext == "ifx") {
            let relative = path.strip_prefix(root).expect("under root");
            let parts: Vec<_> = relative
                .components()
                .map(|part| part.as_os_str().to_string_lossy())
                .collect();
            found.push(parts.join("/"));
        }
    }
}

#[test]
fn index_lists_exactly_the_example_folders() {
    let listed = listed_examples();
    let unique: BTreeSet<&String> = listed.iter().collect();
    assert_eq!(unique.len(), listed.len(), "duplicate ids in index.json");

    let mut on_disk = BTreeSet::new();
    for category in std::fs::read_dir(examples_root()).expect("examples folder") {
        let category = category.expect("entry").path();
        if !category.is_dir() {
            continue;
        }
        for example in std::fs::read_dir(&category).expect("category folder") {
            let example = example.expect("entry").path();
            if example.is_dir() {
                let name = |path: &Path| {
                    path.file_name()
                        .expect("name")
                        .to_string_lossy()
                        .into_owned()
                };
                on_disk.insert(format!("{}/{}", name(&category), name(&example)));
            }
        }
    }
    let listed: BTreeSet<String> = listed.into_iter().collect();
    let unlisted: Vec<_> = on_disk.difference(&listed).collect();
    let missing: Vec<_> = listed.difference(&on_disk).collect();
    assert!(
        unlisted.is_empty(),
        "folders missing from index.json: {unlisted:?}"
    );
    assert!(
        missing.is_empty(),
        "listed in index.json but not on disk: {missing:?}"
    );
}

#[test]
fn every_example_prints_its_expected_output() {
    let listed = listed_examples();
    assert!(listed.len() >= 19, "only {} examples listed", listed.len());
    for id in &listed {
        let folder = examples_root().join(id);
        // The playground shows the description; make sure it is there for every example.
        assert!(
            folder.join("description.html").is_file(),
            "{id} has no description.html"
        );
        let expected = std::fs::read_to_string(folder.join("output.txt"))
            .unwrap_or_else(|_| panic!("{id} has no output.txt"));
        let program = load_file(id, "main.ifx");
        let mut host = BufferedHost::default();
        if let Err(fatal) = run_main(&program, &mut host, &RunOptions::default()) {
            panic!("{id} failed: {fatal:?}");
        }
        assert_eq!(host.output, expected, "stdout of {id}");
    }
}

#[test]
fn every_example_test_passes() {
    let mut examples_with_tests = 0;
    let mut test_count = 0;
    for id in listed_examples() {
        let root = examples_root().join(&id);
        let tests = root.join("tests");
        if !tests.is_dir() {
            continue;
        }
        examples_with_tests += 1;
        let mut files = Vec::new();
        ifx_files(&root, &tests, &mut files);
        files.sort();
        assert!(!files.is_empty(), "{id}/tests has no .ifx file");
        for file in files {
            let program = load_file(&id, &file);
            let module = entry_module(&program);
            let names = public_functions(&program, &module);
            assert!(!names.is_empty(), "{id}/{file} has no test");
            for name in names {
                let mut host = BufferedHost::default();
                let result = call_function(
                    &program,
                    &module,
                    &name,
                    capabilities(&program, &module, &name),
                    &mut host,
                    &RunOptions::default(),
                );
                assert_eq!(result, Ok(Value::ok(Value::unit())), "{id}/{file} {name}");
                test_count += 1;
            }
        }
    }
    // types/records (2 tests) and testing/unitTests (4 tests) at the time of writing.
    assert!(
        examples_with_tests >= 2,
        "{examples_with_tests} examples with tests"
    );
    assert!(test_count >= 6, "only {test_count} tests ran");
}
