//! Snapshot tests for the lexer.
//!
//! - Every file in `examples/` must lex without errors; its tokens are snapshotted.
//! - Every file in `tests/fixtures/lex/` exercises one category of lexical error; its
//!   diagnostics are snapshotted.
//!
//! Review snapshot changes with `cargo insta review`.

mod common;

use common::{ifx_files, load, manifest_dir, render_diagnostics, render_tokens, snapshot_name};
use inflexible_syntax::lex;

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
