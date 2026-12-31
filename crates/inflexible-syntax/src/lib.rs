//! Front-end of the inflexible language: source text to tokens, tokens to an AST, and the
//! canonical formatter.
//!
//! See `docs/SPEC.md` for the language definition.

pub mod ast;
pub mod diagnostic;
pub mod format;
pub mod lexer;
pub mod parser;
pub mod source;
pub mod span;
pub mod token;

pub use ast::Module;
pub use diagnostic::{Diagnostic, Label};
pub use format::{format, format_errors, format_module};
pub use lexer::lex;
pub use parser::{parse, parse_file, parse_type};
pub use source::{Location, SourceFile};
pub use span::Span;
pub use token::{Token, TokenKind};

/// File extension used by inflexible source files.
pub const FILE_EXTENSION: &str = "ifx";
