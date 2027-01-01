//! Parser: tokens to AST, following the grammar in `docs/SPEC.md` (section 10).
//!
//! Parsing happens in three steps:
//!
//! 1. Comments are removed. A block of `//` lines directly above a top-level `fn`, `type` or
//!    `let` becomes that declaration's documentation.
//! 2. The tokens are split into top-level declarations: a new one starts at every `import`,
//!    `pub`, `fn`, `type` or `let` in column 1. Each declaration is parsed on its own, so a
//!    syntax error never hides the errors of the declarations after it.
//! 3. Each declaration is parsed with chumsky combinators (`decl`, `types`, `expr`, `pattern`),
//!    and the module-level rules (declaration order, a single type) are checked.

mod decl;
mod error;
mod expr;
mod pattern;
mod types;

use std::ops::Range;

use chumsky::input::{Input as _, MappedInput, ValueInput};
use chumsky::prelude::*;

use crate::ast::{Ident, Import, Module, TypeExpr};
use crate::diagnostic::Diagnostic;
use crate::lexer::lex;
use crate::source::SourceFile;
use crate::span::Span;
use crate::token::{Token, TokenKind};

use decl::Item;
use error::ParseError;

/// chumsky configuration shared by every parser in this module.
type Extra = extra::Err<ParseError>;

/// Any token stream with inflexible tokens and spans.
trait TokenInput<'src>: ValueInput<'src, Token = TokenKind, Span = Span> {}

impl<'src, T> TokenInput<'src> for T where T: ValueInput<'src, Token = TokenKind, Span = Span> {}

impl chumsky::span::Span for Span {
    type Context = ();
    type Offset = u32;

    fn new((): (), range: Range<u32>) -> Self {
        Span {
            start: range.start,
            end: range.end,
        }
    }

    fn context(&self) {}

    fn start(&self) -> u32 {
        self.start
    }

    fn end(&self) -> u32 {
        self.end
    }
}

/// Lexes and parses a file.
///
/// Syntax errors inside a declaration that already has a lexical error are dropped, because
/// they are usually a consequence of it (an unclosed `(`, for example).
pub fn parse_file(source: &SourceFile) -> (Module, Vec<Diagnostic>) {
    let (tokens, mut diagnostics) = lex(source);
    let lexical: Vec<Span> = diagnostics.iter().map(|d| d.primary.span).collect();
    let (module, syntax) = parse_declarations(&tokens, source, &lexical);
    diagnostics.extend(syntax);
    diagnostics.sort_by_key(|d| (d.primary.span.start, d.primary.span.end));
    (module, diagnostics)
}

/// Parses the tokens of a file into a module. The module contains every declaration that could
/// be parsed, even when there are errors.
pub fn parse(tokens: &[Token], source: &SourceFile) -> (Module, Vec<Diagnostic>) {
    parse_declarations(tokens, source, &[])
}

/// Parses a type written on its own, such as `fn(List(T), fn(T) -> U) -> List(U)`. The
/// standard library declares its signatures this way, in the language's own type syntax.
pub fn parse_type(text: &str) -> Result<TypeExpr, Vec<Diagnostic>> {
    let source = SourceFile::new("<type>", text);
    let (tokens, lexical) = lex(&source);
    if !lexical.is_empty() {
        return Err(lexical);
    }
    let tokens: Vec<Token> = tokens
        .into_iter()
        .filter(|token| !matches!(token.kind, TokenKind::Newline { .. } | TokenKind::Eof))
        .collect();
    let input = tokens
        .as_slice()
        .map(Span::empty(text.len()), split_token as SplitToken<'_>);
    types::type_expr::<TokenStream<'_>>()
        .then_ignore(end())
        .parse(input)
        .into_result()
        .map_err(|errors| {
            errors
                .into_iter()
                .map(|e| error::to_diagnostic(e, &tokens, "end of the type"))
                .collect()
        })
}

fn parse_declarations(
    tokens: &[Token],
    source: &SourceFile,
    lexical_errors: &[Span],
) -> (Module, Vec<Diagnostic>) {
    let chunks = split_declarations(tokens, source);
    let parser = decl::item::<TokenStream<'_>>();
    let mut items = Vec::new();
    let mut diagnostics = Vec::new();

    let last = chunks.len().saturating_sub(1);
    for (index, chunk) in chunks.iter().enumerate() {
        let Some(last_token) = chunk.tokens.last() else {
            continue;
        };
        let range = Span {
            start: chunk.tokens[0].span.start,
            end: last_token.span.end,
        };
        let end_of_input = if index == last {
            "end of file"
        } else {
            "next declaration"
        };
        let input = chunk.tokens.as_slice().map(
            Span::empty(range.end as usize),
            split_token as SplitToken<'_>,
        );
        let (item, errors) = parser.parse(input).into_output_errors();

        let has_lexical_error = lexical_errors
            .iter()
            .any(|span| span.start >= range.start && span.start <= range.end);
        if !has_lexical_error {
            diagnostics.extend(
                errors
                    .into_iter()
                    .map(|e| error::to_diagnostic(e, &chunk.tokens, end_of_input)),
            );
        }
        if let Some(item) = item {
            items.push(item.with_doc(chunk.doc.clone()));
        }
    }

    let module = assemble(items, &mut diagnostics);
    diagnostics.sort_by_key(|d| (d.primary.span.start, d.primary.span.end));
    (module, diagnostics)
}

type TokenStream<'a> = MappedInput<'a, TokenKind, Span, &'a [Token]>;
type SplitToken<'a> = fn(&'a Token) -> (&'a TokenKind, &'a Span);

fn split_token(token: &Token) -> (&TokenKind, &Span) {
    (&token.kind, &token.span)
}

/// The tokens of one top-level declaration, without comments.
#[derive(Debug, Default)]
struct Chunk {
    doc: Option<String>,
    tokens: Vec<Token>,
}

/// Removes comments, collects documentation and splits the tokens into declarations.
fn split_declarations(tokens: &[Token], source: &SourceFile) -> Vec<Chunk> {
    let mut chunks: Vec<Chunk> = vec![Chunk::default()];
    let mut doc_lines: Vec<String> = Vec::new();
    let mut index = 0;

    while index < tokens.len() {
        let token = &tokens[index];
        index += 1;
        let at_line_start = source.location(token.span.start).column == 1;

        match &token.kind {
            TokenKind::Eof => break,
            TokenKind::Comment(text) => {
                let follows_line_break = chunks
                    .last()
                    .and_then(|chunk| chunk.tokens.last())
                    .is_none_or(|last| matches!(last.kind, TokenKind::Newline { .. }));
                // A comment on its own line takes its line break with it.
                let mut blank_line_after = false;
                if follows_line_break
                    && let Some(Token {
                        kind:
                            TokenKind::Newline {
                                blank_line_after: blank,
                            },
                        ..
                    }) = tokens.get(index)
                {
                    blank_line_after = *blank;
                    index += 1;
                }
                // Any comment line counts, whatever its indentation: the formatter moves
                // top-level comments to column 1, so indentation cannot decide what they mean.
                doc_lines.push(text.clone());
                if blank_line_after {
                    doc_lines.clear();
                }
                continue;
            }
            _ => {}
        }

        // `pub` followed by a PascalCase name is a `pub` constructor inside a type (decision
        // 0029), wherever its line starts.
        let pub_constructor = token.kind == TokenKind::Pub
            && matches!(
                tokens.get(index).map(|next| &next.kind),
                Some(TokenKind::UpperIdent(_))
            );
        let starts_declaration = at_line_start
            && !pub_constructor
            && matches!(
                token.kind,
                TokenKind::Import
                    | TokenKind::Pub
                    | TokenKind::Fn
                    | TokenKind::Type
                    | TokenKind::Let
            );
        if starts_declaration {
            let doc = (!doc_lines.is_empty() && token.kind != TokenKind::Import)
                .then(|| doc_lines.join("\n"));
            chunks.push(Chunk {
                doc,
                tokens: Vec::new(),
            });
        }
        doc_lines.clear();

        let current = chunks.last_mut().expect("there is always a chunk");
        // Line breaks before the first declaration (an empty file, or one that starts with
        // comments) carry no meaning.
        if current.tokens.is_empty() && matches!(token.kind, TokenKind::Newline { .. }) {
            continue;
        }
        current.tokens.push(token.clone());
    }

    chunks.retain(|chunk| !chunk.tokens.is_empty());
    chunks
}

/// Groups declarations into a module, checking their order (SPEC 4.5) and that there is at
/// most one type (SPEC 4.1).
fn assemble(items: Vec<Item>, diagnostics: &mut Vec<Diagnostic>) -> Module {
    let mut module = Module::default();
    // The first declaration of each group, to explain order errors.
    let mut first_of_group: [Option<Span>; 4] = [None; 4];

    for item in items {
        let group = item.group();
        // A second type gets its own error below; an order error would only repeat it.
        let is_second_type = matches!(item, Item::Type(_)) && module.type_decl.is_some();
        let mut out_of_order = false;
        if !is_second_type
            && let Some((later_group, later_span)) = first_of_group
                .iter()
                .enumerate()
                .skip(group + 1)
                .find_map(|(g, span)| span.map(|span| (g, span)))
        {
            diagnostics.push(
                Diagnostic::new(
                    format!(
                        "{} must come before {}",
                        GROUP_NAMES[group], GROUP_NAMES[later_group]
                    ),
                    item.head_span(),
                )
                .with_label(format!("this {} is out of order", GROUP_SINGULAR[group]))
                .with_secondary(
                    later_span,
                    format!("first {} is here", GROUP_SINGULAR[later_group]),
                )
                .with_help("a file has, in this order: imports, its type, constants, functions"),
            );
            out_of_order = true;
        }
        first_of_group[group].get_or_insert(item.head_span());

        match item {
            Item::Import(import) => {
                if !out_of_order && let Some(previous) = module.imports.last() {
                    check_import_order(previous, &import, diagnostics);
                }
                module.imports.push(import);
            }
            Item::Type(decl) => match &module.type_decl {
                Some(first) => diagnostics.push(
                    Diagnostic::new("a module has at most one type", decl.name.span)
                        .with_label("second type")
                        .with_secondary(first.name.span, "first type is here")
                        .with_help(format!(
                            "move `{}` to its own file, `{}.ifx`",
                            decl.name.name,
                            module_name_for(&decl.name)
                        )),
                ),
                None => module.type_decl = Some(decl),
            },
            Item::Const(decl) => module.consts.push(decl),
            Item::Fn(decl) => module.functions.push(decl),
        }
    }
    module
}

const GROUP_NAMES: [&str; 4] = ["imports", "the type", "constants", "functions"];
const GROUP_SINGULAR: [&str; 4] = ["import", "type", "constant", "function"];

fn check_import_order(previous: &Import, import: &Import, diagnostics: &mut Vec<Diagnostic>) {
    let (before, after) = (previous.path_text(), import.path_text());
    if after < before {
        diagnostics.push(
            Diagnostic::new("imports must be in alphabetical order", import.span)
                .with_label(format!("`{after}` should come before `{before}`"))
                .with_help(format!("move `import {after}` above `import {before}`")),
        );
    } else if after == before {
        diagnostics.push(
            Diagnostic::new(format!("`{after}` is imported twice"), import.span)
                .with_label("repeated import")
                .with_secondary(previous.span, "first imported here")
                .with_help("remove this line"),
        );
    }
}

/// The file name a type would live in: `HttpClient` lives in `httpClient.ifx`.
fn module_name_for(type_name: &Ident) -> String {
    let mut chars = type_name.name.chars();
    match chars.next() {
        Some(first) => first.to_ascii_lowercase().to_string() + chars.as_str(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests;
