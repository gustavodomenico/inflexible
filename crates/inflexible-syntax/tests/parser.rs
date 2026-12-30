//! Snapshot tests for the parser.
//!
//! - Every file in `examples/` must parse without errors; its syntax tree is snapshotted.
//! - Every file in `tests/fixtures/parse/` exercises one group of syntax errors; it must be
//!   lexically valid, and its diagnostics are snapshotted.
//!
//! Review snapshot changes with `cargo insta review`.

mod common;

use common::{ifx_files, load, manifest_dir, render_diagnostics, snapshot_name};
use inflexible_syntax::{ast, lex, parse_file};

#[test]
fn examples_parse_without_errors() {
    let root = manifest_dir().join("../../examples");
    for file in ifx_files(&root) {
        let (name, display) = snapshot_name(&root, &file);
        let source = load(&file, &display);
        let (module, diagnostics) = parse_file(&source);
        assert!(
            diagnostics.is_empty(),
            "{display} has errors:\n{}",
            render_diagnostics(&source, &diagnostics)
        );
        insta::with_settings!({ description => display.clone(), omit_expression => true }, {
            insta::assert_snapshot!(format!("ast_{name}"), ast::dump(&module, &source));
        });
    }
}

#[test]
fn syntax_error_fixtures() {
    let root = manifest_dir().join("tests/fixtures/parse");
    for file in ifx_files(&root) {
        let (name, display) = snapshot_name(&root, &file);
        let source = load(&file, &display);
        let (_, lexical) = lex(&source);
        assert!(
            lexical.is_empty(),
            "{display} must be lexically valid:\n{}",
            render_diagnostics(&source, &lexical)
        );
        let (_, diagnostics) = parse_file(&source);
        assert!(
            !diagnostics.is_empty(),
            "{display} should have syntax errors"
        );
        insta::with_settings!({ description => display.clone(), omit_expression => true }, {
            insta::assert_snapshot!(
                format!("parse_errors_{name}"),
                render_diagnostics(&source, &diagnostics)
            );
        });
    }
}
