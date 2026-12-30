//! Helpers shared by the snapshot tests.

#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};

use inflexible_syntax::{Diagnostic, SourceFile, Token};

pub fn manifest_dir() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

pub fn ifx_files(dir: &Path) -> Vec<PathBuf> {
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

/// `examples/types/records/tests/userTest.ifx` -> `types_records_tests_userTest`.
pub fn snapshot_name(root: &Path, file: &Path) -> (String, String) {
    let relative = file.strip_prefix(root).expect("file under root");
    let display = relative.to_string_lossy().replace('\\', "/");
    let name = display.trim_end_matches(".ifx").replace('/', "_");
    (name, display)
}

pub fn load(file: &Path, display: &str) -> SourceFile {
    SourceFile::new(display, fs::read_to_string(file).expect("readable file"))
}

pub fn render_tokens(source: &SourceFile, tokens: &[Token]) -> String {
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

pub fn render_diagnostics(source: &SourceFile, diagnostics: &[Diagnostic]) -> String {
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
