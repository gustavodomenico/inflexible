//! Tests for the canonical formatter (SPEC 8).
//!
//! - Every file in `examples/` is canonical.
//! - Every file in `tests/fixtures/format/input/` formats to the file of the same name in
//!   `expected/`, and formatting is idempotent, keeps the syntax tree and keeps the comments.
//! - The layout is a function of the program alone: rewriting a file with arbitrary spaces,
//!   indentation and line breaks (where they are allowed) formats to the same text.
//! - Files in `errors/` parse but are not canonical; their formatting errors are snapshotted.
//! - Files in `refused/` cannot be formatted; the reasons are snapshotted.

mod common;

use std::fs;

use common::{ifx_files, load, manifest_dir, render_diagnostics, snapshot_name};
use inflexible_syntax::{SourceFile, Token, TokenKind, format, format_errors, lex, parse_file};

fn format_ok(source: &SourceFile) -> String {
    match format(source) {
        Ok(text) => text,
        Err(errors) => panic!(
            "{} cannot be formatted:\n{}",
            source.name(),
            render_diagnostics(source, &errors)
        ),
    }
}

/// The syntax tree, without positions.
fn tree(source: &SourceFile) -> String {
    let (module, diagnostics) = parse_file(source);
    assert!(diagnostics.is_empty(), "{} does not parse", source.name());
    strip_spans(&format!("{module:#?}"))
}

/// Removes every `Span { start: .., end: .. }` from a debug rendering.
fn strip_spans(debug: &str) -> String {
    let mut out = String::with_capacity(debug.len());
    let mut rest = debug;
    while let Some(index) = rest.find("Span {") {
        out.push_str(&rest[..index]);
        let close = rest[index..].find('}').expect("a span closes") + index;
        rest = &rest[close + 1..];
    }
    out.push_str(rest);
    out
}

fn comments(source: &SourceFile) -> Vec<String> {
    let (tokens, _) = lex(source);
    tokens
        .into_iter()
        .filter_map(|token| match token.kind {
            TokenKind::Comment(text) => Some(text),
            _ => None,
        })
        .collect()
}

/// Checks the properties every formatted file has.
fn check_properties(source: &SourceFile, formatted: &str) {
    let formatted_source = SourceFile::new(source.name(), formatted);
    assert_eq!(
        format_ok(&formatted_source),
        formatted,
        "{}: formatting is not idempotent",
        source.name()
    );
    assert_eq!(
        tree(source),
        tree(&formatted_source),
        "{}: formatting changed the syntax tree",
        source.name()
    );
    assert_eq!(
        comments(source),
        comments(&formatted_source),
        "{}: formatting changed the comments",
        source.name()
    );
    let errors = format_errors(&formatted_source, &parse_file(&formatted_source).0);
    let long_lines = formatted.lines().any(|line| line.chars().count() > 100);
    assert_eq!(
        errors.is_empty(),
        !long_lines,
        "{}: unexpected formatting errors in canonical text:\n{}",
        source.name(),
        render_diagnostics(&formatted_source, &errors)
    );
    for seed in 1..=8 {
        let scrambled = scramble(&formatted_source, seed);
        let scrambled_source = SourceFile::new(source.name(), scrambled.clone());
        assert_eq!(
            format_ok(&scrambled_source),
            formatted,
            "{}: the layout of this rewrite changed the result:\n{scrambled}",
            source.name()
        );
    }
}

#[test]
fn examples_are_canonical() {
    let root = manifest_dir().join("../../examples");
    for file in ifx_files(&root) {
        let (_, display) = snapshot_name(&root, &file);
        let source = load(&file, &display);
        let formatted = format_ok(&source);
        assert_eq!(formatted, source.text(), "{display} is not canonical");
        assert!(
            format_errors(&source, &parse_file(&source).0).is_empty(),
            "{display} has formatting errors"
        );
        check_properties(&source, &formatted);
    }
}

#[test]
fn inputs_format_to_the_expected_text() {
    let root = manifest_dir().join("tests/fixtures/format");
    for file in ifx_files(&root.join("input")) {
        let (name, display) = snapshot_name(&root, &file);
        let source = load(&file, &display);
        let expected_path = root
            .join("expected")
            .join(file.file_name().expect("a file name"));
        let expected = fs::read_to_string(&expected_path)
            .unwrap_or_else(|_| panic!("{} is missing", expected_path.display()));
        let formatted = format_ok(&source);
        assert_eq!(formatted, expected, "{name}: unexpected canonical text");
        check_properties(&source, &formatted);
    }
}

#[test]
fn formatting_error_fixtures() {
    let root = manifest_dir().join("tests/fixtures/format/errors");
    for file in ifx_files(&root) {
        let (name, display) = snapshot_name(&root, &file);
        let source = load(&file, &display);
        let (module, diagnostics) = parse_file(&source);
        assert!(
            diagnostics.is_empty(),
            "{display} must parse:\n{}",
            render_diagnostics(&source, &diagnostics)
        );
        let errors = format_errors(&source, &module);
        assert!(!errors.is_empty(), "{display} should not be canonical");
        insta::with_settings!({ description => display.clone(), omit_expression => true }, {
            insta::assert_snapshot!(format!("format_errors_{name}"), render_diagnostics(&source, &errors));
        });
    }
}

#[test]
fn refused_fixtures() {
    let root = manifest_dir().join("tests/fixtures/format/refused");
    for file in ifx_files(&root) {
        let (name, display) = snapshot_name(&root, &file);
        let source = load(&file, &display);
        let errors = format(&source).expect_err("the file must be refused");
        insta::with_settings!({ description => display.clone(), omit_expression => true }, {
            insta::assert_snapshot!(format!("format_refused_{name}"), render_diagnostics(&source, &errors));
        });
    }
}

// ----- scrambling the layout -------------------------------------------------------------------

/// A small deterministic generator, so failures can be reproduced.
struct Random(u64);

impl Random {
    fn below(&mut self, n: u64) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) % n
    }
}

/// Rewrites a valid file with the same tokens and comments but arbitrary layout: random spaces
/// between tokens, random indentation, line breaks inside `()` and `[]`, extra blank lines
/// inside blocks and between declarations. Blank lines next to comments are kept, since they
/// decide what a top-level comment documents.
fn scramble(source: &SourceFile, seed: u64) -> String {
    let text = source.text();
    let (tokens, errors) = lex(source);
    assert!(errors.is_empty(), "{} must lex", source.name());
    let mut random = Random(seed);
    let mut out = String::new();
    // `true` for `(` and `[`, `false` for `{`.
    let mut delimiters: Vec<bool> = Vec::new();
    let mut at_line_start = true;
    let mut index = 0;

    let indent = |random: &mut Random, delimiters: &[bool]| -> String {
        if delimiters.is_empty() {
            String::new()
        } else {
            " ".repeat(1 + random.below(6) as usize)
        }
    };

    while index < tokens.len() {
        let token: &Token = &tokens[index];
        let breakable = delimiters.last() == Some(&true);
        match &token.kind {
            TokenKind::Eof => break,
            TokenKind::Newline { blank_line_after } => {
                let previous_comment =
                    index > 0 && matches!(tokens[index - 1].kind, TokenKind::Comment(_));
                let next_comment = matches!(
                    tokens.get(index + 1).map(|t| &t.kind),
                    Some(TokenKind::Comment(_))
                );
                out.push('\n');
                if *blank_line_after || (!previous_comment && !next_comment && random.below(3) == 0)
                {
                    out.push('\n');
                }
                if !matches!(
                    tokens.get(index + 1).map(|t| &t.kind),
                    Some(TokenKind::Eof) | None
                ) {
                    out.push_str(&indent(&mut random, &delimiters));
                }
                at_line_start = true;
                index += 1;
                continue;
            }
            TokenKind::Comment(_) => {
                if !at_line_start {
                    out.push('\n');
                    out.push_str(&indent(&mut random, &delimiters));
                }
                out.push_str(&text[token.span.range()]);
                if breakable {
                    out.push('\n');
                    out.push_str(&indent(&mut random, &delimiters));
                    at_line_start = true;
                } else {
                    at_line_start = false;
                }
                index += 1;
                continue;
            }
            _ => {}
        }

        if !at_line_start {
            if breakable && random.below(3) == 0 {
                out.push('\n');
                out.push_str(&indent(&mut random, &delimiters));
            } else {
                out.push_str(&" ".repeat(1 + random.below(2) as usize));
            }
        }
        at_line_start = false;

        match token.kind {
            TokenKind::StringStart => {
                // A string, with any strings nested in its interpolations, is one unit.
                let start = token.span.start as usize;
                let mut depth = 0;
                let mut end = start;
                while index < tokens.len() {
                    match tokens[index].kind {
                        TokenKind::StringStart => depth += 1,
                        TokenKind::StringEnd => depth -= 1,
                        _ => {}
                    }
                    end = tokens[index].span.end as usize;
                    index += 1;
                    if depth == 0 {
                        break;
                    }
                }
                out.push_str(&text[start..end]);
                continue;
            }
            TokenKind::LeftParen | TokenKind::LeftBracket => delimiters.push(true),
            TokenKind::LeftBrace => delimiters.push(false),
            TokenKind::RightParen | TokenKind::RightBracket | TokenKind::RightBrace => {
                delimiters.pop();
            }
            _ => {}
        }
        out.push_str(&text[token.span.range()]);
        index += 1;
    }
    out
}
