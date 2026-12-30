//! WebAssembly bindings for the browser playground.
//!
//! The logic lives in plain Rust functions ([`check_json`], [`dump_ast`], [`version`]) so it can
//! be unit tested natively; the `#[wasm_bindgen]` exports are thin wrappers around them.
//!
//! [`check_json`] returns JSON with this shape (camelCase keys):
//!
//! ```ts
//! interface CheckResult { diagnostics: WasmDiagnostic[] }
//! interface WasmDiagnostic { message: string; help: string | null; primary: WasmLabel; secondary: WasmLabel[] }
//! interface WasmLabel {
//!   message: string;
//!   startLine: number; startColumn: number; endLine: number; endColumn: number;
//! }
//! ```
//!
//! Lines and columns are 1-based. Columns count UTF-16 code units, which is what Monaco expects,
//! and the end position is exclusive. Empty spans are reported as-is (`endColumn == startColumn`).

use inflexible_syntax::{Diagnostic, Label, SourceFile, Span, ast, parse_file};
use serde::Serialize;
use wasm_bindgen::prelude::wasm_bindgen;

/// Name given to the playground buffer. It never reaches the output.
const FILE_NAME: &str = "main.ifx";

/// The result of checking a source text.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckResult {
    pub diagnostics: Vec<WasmDiagnostic>,
}

/// A [`Diagnostic`] with editor positions instead of byte offsets.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WasmDiagnostic {
    pub message: String,
    pub help: Option<String>,
    pub primary: WasmLabel,
    pub secondary: Vec<WasmLabel>,
}

/// A [`Label`] with 1-based lines and UTF-16 columns; the end is exclusive.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WasmLabel {
    pub message: String,
    pub start_line: usize,
    pub start_column: usize,
    pub end_line: usize,
    pub end_column: usize,
}

/// A 1-based line and a 1-based column counted in UTF-16 code units.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Position {
    line: usize,
    column: usize,
}

/// Lexes and parses `source`, returning every diagnostic in editor coordinates.
pub fn check(source: &str) -> CheckResult {
    let file = SourceFile::new(FILE_NAME, source);
    let (_, diagnostics) = parse_file(&file);
    CheckResult {
        diagnostics: diagnostics
            .iter()
            .map(|diagnostic| convert_diagnostic(source, diagnostic))
            .collect(),
    }
}

/// [`check`] serialized as JSON.
pub fn check_json(source: &str) -> String {
    serde_json::to_string(&check(source)).expect("check results always serialize")
}

/// The syntax tree of `source` as indented text, produced even when there are errors.
pub fn dump_ast(source: &str) -> String {
    let file = SourceFile::new(FILE_NAME, source);
    let (module, _) = parse_file(&file);
    ast::dump(&module, &file)
}

/// The version of this crate.
pub fn version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

fn convert_diagnostic(text: &str, diagnostic: &Diagnostic) -> WasmDiagnostic {
    WasmDiagnostic {
        message: diagnostic.message.clone(),
        help: diagnostic.help.clone(),
        primary: convert_label(text, &diagnostic.primary),
        secondary: diagnostic
            .secondary
            .iter()
            .map(|label| convert_label(text, label))
            .collect(),
    }
}

fn convert_label(text: &str, label: &Label) -> WasmLabel {
    let Span { start, end } = label.span;
    let start = position(text, start);
    let end = position(text, end);
    WasmLabel {
        message: label.message.clone(),
        start_line: start.line,
        start_column: start.column,
        end_line: end.line,
        end_column: end.column,
    }
}

/// Converts a byte offset into a line and a UTF-16 column.
///
/// Offsets past the end are clamped to the end, and offsets inside a multi-byte character are
/// moved back to its first byte.
fn position(text: &str, offset: u32) -> Position {
    let mut offset = (offset as usize).min(text.len());
    while !text.is_char_boundary(offset) {
        offset -= 1;
    }
    let prefix = &text[..offset];
    let line_start = prefix.rfind('\n').map_or(0, |index| index + 1);
    Position {
        line: prefix.matches('\n').count() + 1,
        column: prefix[line_start..].encode_utf16().count() + 1,
    }
}

// ----- JavaScript exports ----------------------------------------------------------------

/// Lexes and parses `source` and returns a JSON-encoded `CheckResult`:
///
/// ```ts
/// interface CheckResult { diagnostics: WasmDiagnostic[] }
/// interface WasmDiagnostic { message: string; help: string | null; primary: WasmLabel; secondary: WasmLabel[] }
/// interface WasmLabel { message: string; startLine: number; startColumn: number; endLine: number; endColumn: number }
/// ```
///
/// Lines and columns are 1-based, columns count UTF-16 code units and the end is exclusive.
/// Empty spans are reported as-is (`endColumn == startColumn`).
#[wasm_bindgen(js_name = check)]
pub fn check_export(source: &str) -> String {
    check_json(source)
}

/// The syntax tree of `source` as indented text, produced even when there are errors.
#[wasm_bindgen(js_name = dumpAst)]
pub fn dump_ast_export(source: &str) -> String {
    dump_ast(source)
}

/// The version of the inflexible front end, such as `"0.1.0"`.
#[wasm_bindgen(js_name = version)]
pub fn version_export() -> String {
    version()
}

#[cfg(test)]
mod tests;
