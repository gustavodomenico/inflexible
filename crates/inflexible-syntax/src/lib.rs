//! Front-end of the inflexible language: source text to tokens (and, later, to an AST).
//!
//! See `docs/SPEC.md` for the language definition.

pub mod diagnostic;
pub mod lexer;
pub mod source;
pub mod span;
pub mod token;

pub use diagnostic::{Diagnostic, Label};
pub use lexer::lex;
pub use source::{Location, SourceFile};
pub use span::Span;
pub use token::{Token, TokenKind};

/// File extension used by inflexible source files.
pub const FILE_EXTENSION: &str = "ifx";
