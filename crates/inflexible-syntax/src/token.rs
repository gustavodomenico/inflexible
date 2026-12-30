//! Tokens produced by the lexer.

use std::fmt;

use crate::span::Span;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TokenKind {
    // Keywords (SPEC 2.4).
    Fn,
    Pub,
    Type,
    Let,
    Match,
    Import,
    And,
    Or,
    Not,

    /// A camelCase name: values, functions, parameters, modules.
    LowerIdent(String),
    /// A PascalCase name: types, constructors, type variables.
    UpperIdent(String),
    /// `_`, the wildcard.
    Underscore,

    /// An integer literal, as decimal digits without separators or leading zeros.
    Int(String),
    /// A float literal, as `digits.digits` without separators.
    Float(String),

    /// The opening `"` of a string.
    StringStart,
    /// Literal text inside a string, with escapes already resolved.
    StringText(String),
    /// `{` starting an interpolation inside a string.
    InterpolationStart,
    /// `}` ending an interpolation inside a string.
    InterpolationEnd,
    /// The closing `"` of a string.
    StringEnd,

    LeftParen,
    RightParen,
    LeftBracket,
    RightBracket,
    LeftBrace,
    RightBrace,
    Comma,
    Colon,
    ColonColon,
    Dot,
    DotDot,
    Arrow,
    Question,
    Equals,

    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    EqualEqual,
    NotEqual,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,

    /// End of a line where line breaks separate items (top level and inside `{}`).
    /// Consecutive line breaks become a single token.
    Newline {
        /// Whether one or more blank lines follow. Documentation comments must be immediately
        /// followed by their declaration, without a blank line.
        blank_line_after: bool,
    },
    /// A `//` comment, without the slashes and the first space.
    Comment(String),
    Eof,
}

impl TokenKind {
    /// Returns the keyword spelled by `word`, if any.
    pub fn keyword(word: &str) -> Option<TokenKind> {
        Some(match word {
            "fn" => TokenKind::Fn,
            "pub" => TokenKind::Pub,
            "type" => TokenKind::Type,
            "let" => TokenKind::Let,
            "match" => TokenKind::Match,
            "import" => TokenKind::Import,
            "and" => TokenKind::And,
            "or" => TokenKind::Or,
            "not" => TokenKind::Not,
            _ => return None,
        })
    }
}

/// How a token is described in error messages.
impl fmt::Display for TokenKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let fixed = match self {
            TokenKind::Fn => "`fn`",
            TokenKind::Pub => "`pub`",
            TokenKind::Type => "`type`",
            TokenKind::Let => "`let`",
            TokenKind::Match => "`match`",
            TokenKind::Import => "`import`",
            TokenKind::And => "`and`",
            TokenKind::Or => "`or`",
            TokenKind::Not => "`not`",
            TokenKind::LowerIdent(name) | TokenKind::UpperIdent(name) => {
                return write!(f, "`{name}`");
            }
            TokenKind::Underscore => "`_`",
            TokenKind::Int(digits) => return write!(f, "integer `{digits}`"),
            TokenKind::Float(digits) => return write!(f, "float `{digits}`"),
            TokenKind::StringStart => "string",
            TokenKind::StringText(_) => "string text",
            TokenKind::InterpolationStart => "`{` (interpolation)",
            TokenKind::InterpolationEnd => "`}` (interpolation)",
            TokenKind::StringEnd => "end of string",
            TokenKind::LeftParen => "`(`",
            TokenKind::RightParen => "`)`",
            TokenKind::LeftBracket => "`[`",
            TokenKind::RightBracket => "`]`",
            TokenKind::LeftBrace => "`{`",
            TokenKind::RightBrace => "`}`",
            TokenKind::Comma => "`,`",
            TokenKind::Colon => "`:`",
            TokenKind::ColonColon => "`::`",
            TokenKind::Dot => "`.`",
            TokenKind::DotDot => "`..`",
            TokenKind::Arrow => "`->`",
            TokenKind::Question => "`?`",
            TokenKind::Equals => "`=`",
            TokenKind::Plus => "`+`",
            TokenKind::Minus => "`-`",
            TokenKind::Star => "`*`",
            TokenKind::Slash => "`/`",
            TokenKind::Percent => "`%`",
            TokenKind::EqualEqual => "`==`",
            TokenKind::NotEqual => "`!=`",
            TokenKind::Less => "`<`",
            TokenKind::LessEqual => "`<=`",
            TokenKind::Greater => "`>`",
            TokenKind::GreaterEqual => "`>=`",
            TokenKind::Newline { .. } => "end of line",
            TokenKind::Comment(_) => "comment",
            TokenKind::Eof => "end of file",
        };
        f.write_str(fixed)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    pub kind: TokenKind,
    pub span: Span,
}
