//! Snapshot tests for the lexer.
//!
//! - Every file in `examples/` must lex without errors; its tokens are snapshotted.
//! - Every file in `tests/fixtures/lex/` exercises one category of lexical error; its
//!   diagnostics are snapshotted.
//!
//! Review snapshot changes with `cargo insta review`.

use std::fs;
use std::path::{Path, PathBuf};

use inflexible_syntax::{Diagnostic, SourceFile, Token, lex};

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
            }
        }
    }
    files.sort();
    assert!(!files.is_empty(), "no .ifx files in {}", dir.display());
    files
}

/// `examples/tests/userTest.ifx` -> `tests_userTest`.
fn snapshot_name(root: &Path, file: &Path) -> (String, String) {
    let relative = file.strip_prefix(root).expect("file under root");
    let display = relative.to_string_lossy().replace('\\', "/");
    let name = display.trim_end_matches(".ifx").replace('/', "_");
    (name, display)
}

fn load(file: &Path, display: &str) -> SourceFile {
    SourceFile::new(display, fs::read_to_string(file).expect("readable file"))
}

fn render_tokens(source: &SourceFile, tokens: &[Token]) -> String {
    tokens
        .iter()
        .map(|token| {
            let location = source.location(token.span.start);
            format!(
                "{:>3}:{:<3} {:?}\n",
                location.line, location.column, token.kind
            )
        })
        .collect()
}

fn render_diagnostics(source: &SourceFile, diagnostics: &[Diagnostic]) -> String {
    let mut out = String::new();
    for diagnostic in diagnostics {
        let at = source.location(diagnostic.primary.span.start);
        out.push_str(&format!(
            "{}:{}: {}\n",
            at.line, at.column, diagnostic.message
        ));
        if !diagnostic.primary.message.is_empty() {
            out.push_str(&format!("  label: {}\n", diagnostic.primary.message));
        }
        for label in &diagnostic.secondary {
            let at = source.location(label.span.start);
            out.push_str(&format!(
                "  at {}:{}: {}\n",
                at.line, at.column, label.message
            ));
        }
        if let Some(help) = &diagnostic.help {
            out.push_str(&format!("  help: {help}\n"));
        }
    }
    out
}

#[test]
fn examples_lex_without_errors() {
    let root = manifest_dir().join("../../examples");
    for file in ifx_files(&root) {
        let (name, display) = snapshot_name(&root, &file);
        let source = load(&file, &display);
        let (tokens, diagnostics) = lex(&source);
        assert!(
            diagnostics.is_empty(),
            "{display} has lexical errors:\n{}",
            render_diagnostics(&source, &diagnostics)
        );
        insta::with_settings!({ description => display.clone(), omit_expression => true }, {
            insta::assert_snapshot!(format!("tokens_{name}"), render_tokens(&source, &tokens));
        });
    }
}

#[test]
fn lexical_error_fixtures() {
    let root = manifest_dir().join("tests/fixtures/lex");
    for file in ifx_files(&root) {
        let (name, display) = snapshot_name(&root, &file);
        let source = load(&file, &display);
        let (_, diagnostics) = lex(&source);
        assert!(
            !diagnostics.is_empty(),
            "{display} should have lexical errors"
        );
        insta::with_settings!({ description => display.clone(), omit_expression => true }, {
            insta::assert_snapshot!(
                format!("lex_errors_{name}"),
                render_diagnostics(&source, &diagnostics)
            );
        });
    }
}
