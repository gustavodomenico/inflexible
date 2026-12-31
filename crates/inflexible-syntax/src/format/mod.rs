//! The canonical formatter (SPEC 8).
//!
//! Inflexible has one layout for each program, so formatting is part of compiling: a file whose
//! text differs from [`format`] of it does not compile, and `inflexible fmt` writes the canonical
//! text. The formatter works from the syntax tree, which says what the program is, and from the
//! comment tokens, which the tree does not keep. Nothing of the original layout is consulted,
//! except the blank lines that separate top-level comments: whether a comment block touches the
//! declaration below decides whether it documents it (SPEC 2.2).
//!
//! - [`layout`] turns the tree into a document of text, possible line breaks and groups;
//! - [`doc`] prints the document at 100 columns;
//! - [`diff`] compares a file with its canonical text and explains the first differences.
//!
//! The formatter refuses files with lexical or syntax errors: it never guesses what a broken
//! program means.

mod diff;
mod doc;
mod layout;

use crate::ast::Module;
use crate::diagnostic::Diagnostic;
use crate::lexer::lex;
use crate::parser::parse_file;
use crate::source::SourceFile;
use crate::span::Span;
use crate::token::TokenKind;

/// The maximum line length, in characters (SPEC 8).
pub const MAX_COLUMNS: usize = doc::WIDTH;

/// A `//` comment of the file.
#[derive(Debug)]
pub(crate) struct Comment {
    span: Span,
    /// The text after `//` and one space, without trailing spaces.
    text: String,
    /// Whether a blank line follows the comment's line.
    blank_line_after: bool,
}

impl Comment {
    /// `// text`, or `//` for an empty comment.
    fn canonical(&self) -> String {
        if self.text.is_empty() {
            "//".to_string()
        } else {
            format!("// {}", self.text)
        }
    }
}

/// The canonical text of `source`. Files with lexical or syntax errors are refused with those
/// errors, and so is a file with a comment the layout has no place for.
pub fn format(source: &SourceFile) -> Result<String, Vec<Diagnostic>> {
    let (module, diagnostics) = parse_file(source);
    if !diagnostics.is_empty() {
        return Err(diagnostics);
    }
    format_module(source, &module).map_err(|diagnostic| vec![*diagnostic])
}

/// The canonical text of a file already parsed without errors into `module`.
pub fn format_module(source: &SourceFile, module: &Module) -> Result<String, Box<Diagnostic>> {
    let comments = comments(source);
    let mut layout = layout::Layout::new(&comments);
    let document = layout.module(module);
    if let Some(comment) = layout.first_unplaced() {
        return Err(Box::new(
            Diagnostic::new("a comment cannot go here", comment.span)
                .with_label("the formatter has no line for this comment")
                .with_help(
                    "a comment goes on its own line before a declaration, a line of a block, a \
                     `match` arm, a constructor, or an item of a list, a call, a parameter list \
                     or a constructor's fields; or before the `}`, `)` or `]` that ends them",
                ),
        ));
    }
    Ok(doc::print(&document))
}

/// The formatting errors of a file parsed without errors into `module`: where its text differs
/// from the canonical text, a few differences at most, and the lines that are too long even in
/// canonical form. An empty list means the file is canonical.
pub fn format_errors(source: &SourceFile, module: &Module) -> Vec<Diagnostic> {
    match format_module(source, module) {
        Ok(canonical) => diff::differences(source, &canonical),
        Err(diagnostic) => vec![*diagnostic],
    }
}

/// Whether a diagnostic is a formatting error that `inflexible fmt` fixes: its help says so.
pub fn is_fixed_by_fmt(diagnostic: &Diagnostic) -> bool {
    diagnostic
        .help
        .as_deref()
        .is_some_and(|help| help.ends_with(diff::FMT_HELP))
}

fn comments(source: &SourceFile) -> Vec<Comment> {
    let text = source.text();
    let (tokens, _) = lex(source);
    tokens
        .into_iter()
        .filter_map(|token| match token.kind {
            TokenKind::Comment(body) => Some(Comment {
                span: token.span,
                text: body,
                blank_line_after: blank_line_after(text, token.span.end as usize),
            }),
            _ => None,
        })
        .collect()
}

/// Whether the line after the one that ends at `end` is blank.
fn blank_line_after(text: &str, end: usize) -> bool {
    let rest = &text[end.min(text.len())..];
    let Some(after) = rest
        .strip_prefix('\n')
        .or_else(|| rest.strip_prefix("\r\n"))
    else {
        return false;
    };
    match after.find('\n') {
        Some(next) => after[..next].trim().is_empty(),
        None => false,
    }
}

#[cfg(test)]
mod tests;
