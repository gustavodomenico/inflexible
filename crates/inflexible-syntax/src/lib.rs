//! Front-end of the inflexible language: source text to tokens, and tokens to an AST.
//!
//! See `docs/SPEC.md` for the language definition.

pub mod ast;
pub mod diagnostic;
pub mod lexer;
pub mod parser;
pub mod source;
pub mod span;
pub mod token;

pub use ast::Module;
pub use diagnostic::{Diagnostic, Label};
pub use lexer::lex;
pub use parser::{parse, parse_file, parse_type};
pub use source::{Location, SourceFile};
pub use span::Span;
pub use token::{Token, TokenKind};

/// File extension used by inflexible source files.
pub const FILE_EXTENSION: &str = "ifx";
