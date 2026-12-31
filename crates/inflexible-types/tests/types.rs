//! Type checking of whole projects:
//!
//! - every example in `examples/` type checks, with all its files (`tests/` included);
//! - every fixture in `tests/fixtures/types/` exercises one type rule, and every fixture in
//!   `tests/fixtures/oneWay/` one "one way" rule (decision 0021); each must have errors,
//!   whose rendering is snapshotted. A fixture is a single `.ifx` file (checked as `main.ifx`,
//!   or as the file of the type it declares: `type Shape` lives in `shape.ifx`, SPEC 4.1) or a
//!   folder holding a project.
//!
//! Review snapshot changes with `cargo insta review`.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use inflexible_types::{FileErrors, check};

fn manifest_dir() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

fn ifx_files(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(current) = pending.pop() {
        for entry in fs::read_dir(&current).expect("readable directory") {
            let path = entry.expect("directory entry").path();
            if path.is_dir() {
                pending.push(path);
            } else if path.extension().is_some_and(|ext| ext == "ifx") {
                files.push(path);
            } else if path.extension().is_some_and(|ext| ext == "yaml") {
                // Resources are read through the provider, not checked as modules.
                files.push(path);
            }
        }
    }
    files.sort();
    files
}

/// Every `.ifx` file (and resource `.yaml` file) under `root`, by path relative to it.
fn project(root: &Path) -> BTreeMap<String, String> {
    ifx_files(root)
        .into_iter()
        .map(|file| {
            let relative = file.strip_prefix(root).expect("file under root");
            let name = relative.to_string_lossy().replace('\\', "/");
            let text = fs::read_to_string(&file).expect("readable file");
            (name, text)
        })
        .collect()
}

/// The file a one-file fixture is checked as: the file of the type it declares, or `main.ifx`.
fn file_for(text: &str) -> String {
    text.lines()
        .find_map(|line| {
            let rest = line.strip_prefix("pub ").unwrap_or(line);
            let name = rest.strip_prefix("type ")?;
            let name: String = name
                .chars()
                .take_while(char::is_ascii_alphanumeric)
                .collect();
            Some(format!(
                "{}{}.ifx",
                name[..1].to_ascii_lowercase(),
                &name[1..]
            ))
        })
        .unwrap_or_else(|| "main.ifx".to_string())
}

fn check_all(sources: &BTreeMap<String, String>) -> Vec<FileErrors> {
    let paths: Vec<&str> = sources
        .keys()
        .map(String::as_str)
        .filter(|path| path.ends_with(".ifx"))
        .collect();
    check(&paths, sources)
}

/// Each error with its location, the source line under it and its labels.
fn render(errors: &[FileErrors]) -> String {
    let mut out = String::new();
    for file in errors {
        let source = &file.source;
        let lines: Vec<&str> = source.text().lines().collect();
        for diagnostic in &file.diagnostics {
            let at = source.location(diagnostic.primary.span.start);
            out.push_str(&format!(
                "{}:{}:{}: {}\n",
                source.name(),
                at.line,
                at.column,
                diagnostic.message
            ));
            let line = lines.get(at.line - 1).copied().unwrap_or("");
            let end = source.location(diagnostic.primary.span.end);
            let width = if end.line == at.line {
                (end.column - at.column).max(1)
            } else {
                line.len().saturating_sub(at.column - 1).max(1)
            };
            out.push_str(&format!("   | {line}\n"));
            out.push_str(&format!(
                "   | {}{} {}\n",
                " ".repeat(at.column - 1),
                "^".repeat(width),
                diagnostic.primary.message
            ));
            for label in &diagnostic.secondary {
                let at = source.location(label.span.start);
                out.push_str(&format!(
                    "   = at {}:{}: {}\n",
                    at.line, at.column, label.message
                ));
            }
            if let Some(help) = &diagnostic.help {
                out.push_str(&format!("   = help: {help}\n"));
            }
        }
    }
    out
}

#[test]
fn examples_type_check() {
    let root = manifest_dir().join("../../examples");
    let mut checked = 0;
    for category in fs::read_dir(&root).expect("examples folder") {
        let category = category.expect("entry").path();
        if !category.is_dir() {
            continue;
        }
        for example in fs::read_dir(&category).expect("category folder") {
            let example = example.expect("entry").path();
            if !example.join("main.ifx").is_file() {
                continue;
            }
            let errors = check_all(&project(&example));
            assert!(
                errors.is_empty(),
                "{} has errors:\n{}",
                example.display(),
                render(&errors)
            );
            checked += 1;
        }
    }
    assert!(checked >= 30, "only {checked} examples checked");
}

#[test]
fn type_error_fixtures() {
    snapshot_fixtures("types");
}

#[test]
fn one_way_fixtures() {
    snapshot_fixtures("oneWay");
}

/// Checks every fixture in `tests/fixtures/<suite>/`, which must have errors, and snapshots
/// them as `<suite>_<fixture>`.
fn snapshot_fixtures(suite: &str) {
    let root = manifest_dir().join("tests/fixtures").join(suite);
    let mut entries: Vec<PathBuf> = fs::read_dir(&root)
        .expect("fixtures folder")
        .map(|entry| entry.expect("entry").path())
        .collect();
    entries.sort();
    assert!(!entries.is_empty(), "no fixtures in {}", root.display());
    for entry in entries {
        let name = entry
            .file_stem()
            .expect("named fixture")
            .to_string_lossy()
            .to_string();
        let sources = if entry.is_dir() {
            project(&entry)
        } else {
            let text = fs::read_to_string(&entry).expect("readable fixture");
            BTreeMap::from([(file_for(&text), text)])
        };
        let errors = check_all(&sources);
        assert!(!errors.is_empty(), "fixture {name} should have errors");
        insta::with_settings!({ description => name.clone(), omit_expression => true }, {
            insta::assert_snapshot!(format!("{suite}_{name}"), render(&errors));
        });
    }
}
