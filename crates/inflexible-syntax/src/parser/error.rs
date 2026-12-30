//! The error type used inside chumsky parsers, and its conversion to `Diagnostic`.
//!
//! chumsky's own `Rich` error cannot carry a `help` text or secondary labels, so the parser uses
//! this type instead. It has two shapes: the usual "expected X, found Y" produced by the
//! combinators, and `Rule`, a complete diagnostic emitted by the structural checks of the
//! grammar (chained comparisons, `..` placement, missing types...).

use chumsky::DefaultExpected;
use chumsky::error::Error;
use chumsky::input::Input;
use chumsky::label::LabelError;
use chumsky::util::MaybeRef;

use crate::diagnostic::Diagnostic;
use crate::span::Span;
use crate::token::{Token, TokenKind};

#[derive(Debug, Clone)]
pub(crate) enum ParseError {
    Unexpected {
        span: Span,
        expected: Vec<Expected>,
        found: Option<TokenKind>,
    },
    Rule(Box<Diagnostic>),
}

impl ParseError {
    pub(crate) fn rule(diagnostic: Diagnostic) -> Self {
        ParseError::Rule(Box::new(diagnostic))
    }
}

/// Something the parser would have accepted at the error position.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Expected {
    Token(TokenKind),
    /// A named grammar rule, such as "an expression".
    Label(&'static str),
    EndOfInput,
}

impl<'src, I> Error<'src, I> for ParseError
where
    I: Input<'src, Token = TokenKind, Span = Span>,
{
    fn merge(self, other: Self) -> Self {
        match (self, other) {
            (
                ParseError::Unexpected {
                    span,
                    mut expected,
                    found,
                },
                ParseError::Unexpected { expected: more, .. },
            ) => {
                for item in more {
                    if !expected.contains(&item) {
                        expected.push(item);
                    }
                }
                ParseError::Unexpected {
                    span,
                    expected,
                    found,
                }
            }
            // A rule violation is always more useful than a list of expected tokens.
            (rule @ ParseError::Rule(_), _) | (_, rule @ ParseError::Rule(_)) => rule,
        }
    }
}

impl<'src, I> LabelError<'src, I, DefaultExpected<'src, TokenKind>> for ParseError
where
    I: Input<'src, Token = TokenKind, Span = Span>,
{
    fn expected_found<E: IntoIterator<Item = DefaultExpected<'src, TokenKind>>>(
        expected: E,
        found: Option<MaybeRef<'src, TokenKind>>,
        span: Span,
    ) -> Self {
        let expected = expected
            .into_iter()
            .filter_map(|item| match item {
                DefaultExpected::Token(token) => Some(Expected::Token(token.into_inner())),
                DefaultExpected::EndOfInput => Some(Expected::EndOfInput),
                _ => None,
            })
            .collect();
        ParseError::Unexpected {
            span,
            expected,
            found: found.map(MaybeRef::into_inner),
        }
    }
}

impl<'src, I> LabelError<'src, I, &'static str> for ParseError
where
    I: Input<'src, Token = TokenKind, Span = Span>,
{
    fn expected_found<E: IntoIterator<Item = &'static str>>(
        expected: E,
        found: Option<MaybeRef<'src, TokenKind>>,
        span: Span,
    ) -> Self {
        ParseError::Unexpected {
            span,
            expected: expected.into_iter().map(Expected::Label).collect(),
            found: found.map(MaybeRef::into_inner),
        }
    }

    fn label_with(&mut self, label: &'static str) {
        if let ParseError::Unexpected { expected, .. } = self {
            expected.clear();
            expected.push(Expected::Label(label));
        }
    }
}

/// Words from other languages that inflexible replaces with something else (SPEC 9). They are
/// ordinary identifiers, so the parser only mentions them when a syntax error happens next to
/// one of them.
fn foreign_word_help(word: &str) -> Option<&'static str> {
    Some(match word {
        "if" | "else" | "switch" | "case" => {
            "inflexible has no `if`: branch with `match` (use `True`/`False` for conditions)"
        }
        "for" | "while" | "loop" | "break" | "continue" => {
            "there are no loops: use recursion or `list::each`, `list::map`, `list::filter`, \
             `list::fold`"
        }
        "return" => "there is no `return`: the last line of a block is its value",
        "mut" | "var" | "const" => "values are immutable: bind a new name with `let`",
        "null" | "nil" | "undefined" => "there is no null: use `Option` (`Some(x)` or `None`)",
        "try" | "catch" | "throw" | "panic" => {
            "there are no exceptions: return a `Result` and propagate it with `?`"
        }
        "true" | "false" => "booleans are written `True` and `False`",
        _ => return None,
    })
}

/// Converts a parser error into a diagnostic. `tokens` are the tokens of the declaration being
/// parsed, used to describe the error in terms of the surrounding code.
pub(crate) fn to_diagnostic(error: ParseError, tokens: &[Token], end_of_input: &str) -> Diagnostic {
    let (span, expected, found) = match error {
        ParseError::Rule(diagnostic) => return *diagnostic,
        ParseError::Unexpected {
            span,
            expected,
            found,
        } => (span, expected, found),
    };
    // A line break token can cover several lines; point at the end of the line instead.
    let span = match found {
        Some(TokenKind::Newline { .. }) | None => Span::empty(span.start as usize),
        _ => span,
    };

    if expected == [Expected::EndOfInput] {
        let found_text = found.map_or_else(|| end_of_input.to_string(), |t| t.to_string());
        return Diagnostic::new(format!("expected a declaration, found {found_text}"), span)
            .with_label("not a declaration")
            .with_help(
                "the top level of a file only has `import`, `type`, `let` and `fn`; code runs \
                 inside functions",
            );
    }

    let found_text = match &found {
        Some(token) => token.to_string(),
        None => end_of_input.to_string(),
    };
    let expected_text = describe_expected(&expected, end_of_input);
    let mut diagnostic = match &expected_text {
        Some(expected_text) => Diagnostic::new(
            format!("expected {expected_text}, found {found_text}"),
            span,
        )
        .with_label(format!("expected {expected_text}")),
        None => Diagnostic::new(format!("unexpected {found_text}"), span),
    };
    if let Some(help) = help_for(span, tokens) {
        diagnostic = diagnostic.with_help(help);
    }
    diagnostic
}

/// A hint based on the tokens around the error.
fn help_for(span: Span, tokens: &[Token]) -> Option<&'static str> {
    let index = tokens
        .iter()
        .position(|token| token.span.start >= span.start)?;
    let found = &tokens[index].kind;
    let previous = index.checked_sub(1).map(|i| &tokens[i].kind);

    for kind in [Some(found), previous].into_iter().flatten() {
        if let TokenKind::LowerIdent(word) = kind
            && let Some(help) = foreign_word_help(word)
        {
            return Some(help);
        }
    }
    let before_previous = index.checked_sub(2).map(|i| &tokens[i].kind);
    match (before_previous, previous, found) {
        (Some(TokenKind::Let), Some(TokenKind::LowerIdent(_)), TokenKind::Colon) => {
            Some("a `let` inside a function has no type annotation: its type is inferred")
        }
        (_, Some(TokenKind::LowerIdent(_)), TokenKind::Equals) => {
            Some("there is no assignment: values are immutable, so bind a new name with `let`")
        }
        _ => None,
    }
}

/// Words for the expected items, such as "an expression or `)`". Lists of operators are
/// summarized: after a complete expression nearly every operator would be accepted.
fn describe_expected(expected: &[Expected], end_of_input: &str) -> Option<String> {
    let mut words: Vec<String> = Vec::new();
    let has_operator = expected
        .iter()
        .any(|item| matches!(item, Expected::Token(token) if is_operator(token)));
    for item in expected {
        let word = match item {
            Expected::Label(label) => label.to_string(),
            // A call or a `module::` path can continue an expression too.
            Expected::Token(token)
                if is_operator(token)
                    || (has_operator
                        && matches!(token, TokenKind::LeftParen | TokenKind::ColonColon)) =>
            {
                continue;
            }
            Expected::Token(token) => token.to_string(),
            Expected::EndOfInput => end_of_input.to_string(),
        };
        if !words.contains(&word) {
            words.push(word);
        }
    }
    if has_operator {
        words.push("an operator".to_string());
    }
    match words.len() {
        0 => None,
        1 => Some(words.remove(0)),
        _ => {
            let last = words.pop().unwrap_or_default();
            Some(format!("{} or {last}", words.join(", ")))
        }
    }
}

fn is_operator(token: &TokenKind) -> bool {
    matches!(
        token,
        TokenKind::Plus
            | TokenKind::Minus
            | TokenKind::Star
            | TokenKind::Slash
            | TokenKind::Percent
            | TokenKind::EqualEqual
            | TokenKind::NotEqual
            | TokenKind::Less
            | TokenKind::LessEqual
            | TokenKind::Greater
            | TokenKind::GreaterEqual
            | TokenKind::And
            | TokenKind::Or
            | TokenKind::Question
            | TokenKind::Dot
    )
}
