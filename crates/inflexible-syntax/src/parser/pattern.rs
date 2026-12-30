//! Patterns of `match` arms (SPEC 5.4, grammar 10.4).

use chumsky::input::Emitter;
use chumsky::prelude::*;

use super::error::ParseError;
use super::expr::{lower, upper};
use super::{Extra, TokenInput};
use crate::ast::{FieldPattern, Pattern, PatternArgs, PatternKind};
use crate::diagnostic::Diagnostic;
use crate::span::Span;
use crate::token::TokenKind;

/// An item of a list pattern: a pattern, or `..rest` (with `None` when the name is missing).
enum ListItem {
    Pattern(Pattern),
    Rest(Option<Pattern>, Span),
}

pub(super) fn pattern<'src, I: TokenInput<'src>>() -> Boxed<'src, 'src, I, Pattern, Extra> {
    recursive(|pattern| {
        let field = lower()
            .then_ignore(just(TokenKind::Colon))
            .then(pattern.clone())
            .map_with(|(name, pattern), e| FieldPattern {
                name,
                pattern,
                span: e.span(),
            });
        let args = choice((
            field
                .separated_by(just(TokenKind::Comma))
                .at_least(1)
                .allow_trailing()
                .collect::<Vec<_>>()
                .map(PatternArgs::Fields),
            pattern
                .clone()
                .map(|inner| PatternArgs::Positional(Box::new(inner))),
        ))
        .delimited_by(just(TokenKind::LeftParen), just(TokenKind::RightParen))
        .or_not()
        .map(|args| args.unwrap_or(PatternArgs::None));

        let constructor_tail = upper().then(args);
        let constructor = constructor_tail
            .clone()
            .map(|(name, args)| PatternKind::Constructor {
                module: None,
                name,
                args,
            });
        let named = lower()
            .then(
                just(TokenKind::ColonColon)
                    .ignore_then(constructor_tail)
                    .or_not(),
            )
            .map(|(head, tail)| match tail {
                None => PatternKind::Bind(head),
                Some((name, args)) => PatternKind::Constructor {
                    module: Some(head),
                    name,
                    args,
                },
            });

        let wildcard = just(TokenKind::Underscore).to(PatternKind::Wildcard);

        let negative = just(TokenKind::Minus).or_not().map(|sign| sign.is_some());
        let int = negative
            .clone()
            .then(select! { TokenKind::Int(digits) => digits })
            .map(|(negative, digits)| {
                PatternKind::Int(if negative {
                    format!("-{digits}")
                } else {
                    digits
                })
            });
        let float = negative
            .then(select! { TokenKind::Float(digits) => digits })
            .validate(|_, e, emitter| {
                emitter.emit(ParseError::rule(
                    Diagnostic::new("floats cannot be used as patterns", e.span())
                        .with_label("float pattern")
                        .with_help("match on a comparison instead: `match x < 1.5 { ... }`"),
                ));
                PatternKind::Error
            });

        let plain_string = select! { TokenKind::StringText(text) => text }
            .or_not()
            .delimited_by(just(TokenKind::StringStart), just(TokenKind::StringEnd))
            .map(|text| PatternKind::String(text.unwrap_or_default()));
        let interpolated_string = just(TokenKind::StringStart)
            .ignore_then(
                any()
                    .filter(|token| *token != TokenKind::StringEnd)
                    .repeated(),
            )
            .then_ignore(just(TokenKind::StringEnd))
            .validate(|(), e, emitter| {
                emitter.emit(ParseError::rule(
                    Diagnostic::new("string patterns cannot have interpolation", e.span())
                        .with_label("interpolated string")
                        .with_help(
                            "a pattern matches fixed text; bind a name and compare it instead",
                        ),
                ));
                PatternKind::Error
            });

        let rest_name = choice((
            lower().map_with(|ident, e| Pattern {
                kind: PatternKind::Bind(ident),
                span: e.span(),
            }),
            just(TokenKind::Underscore).map_with(|_, e| Pattern {
                kind: PatternKind::Wildcard,
                span: e.span(),
            }),
        ));
        let list_item = choice((
            just(TokenKind::DotDot)
                .ignore_then(rest_name.or_not())
                .map_with(|name, e| ListItem::Rest(name, e.span())),
            pattern.map(ListItem::Pattern),
        ));
        let list = list_item
            .separated_by(just(TokenKind::Comma))
            .allow_trailing()
            .collect::<Vec<_>>()
            .delimited_by(just(TokenKind::LeftBracket), just(TokenKind::RightBracket))
            .validate(|items, _, emitter| into_list(items, emitter));

        choice((
            wildcard,
            named,
            constructor,
            int,
            float,
            plain_string,
            interpolated_string,
            list,
        ))
        .map_with(|kind, e| Pattern {
            kind,
            span: e.span(),
        })
        .labelled("a pattern")
    })
    .boxed()
}

/// Builds a list pattern, checking that `..` is last, has an element before it and is followed
/// by a name or `_` (SPEC 5.4).
fn into_list(items: Vec<ListItem>, emitter: &mut Emitter<ParseError>) -> PatternKind {
    let count = items.len();
    let mut patterns = Vec::new();
    let mut rest = None;
    for (index, item) in items.into_iter().enumerate() {
        let (name, span) = match item {
            ListItem::Pattern(pattern) => {
                patterns.push(pattern);
                continue;
            }
            ListItem::Rest(name, span) => (name, span),
        };
        let problem = if index + 1 != count {
            Some((
                "`..` must be the last item of a list pattern",
                "not at the end",
                "`[first, ..rest]` matches a list by its first items; there is no other position",
            ))
        } else if index == 0 {
            Some((
                "`..` needs at least one element before it",
                "nothing before `..`",
                "to match any list, use a name or `_` instead of a list pattern",
            ))
        } else if name.is_none() {
            Some((
                "`..` in a pattern needs a name or `_`",
                "missing name",
                "write `..rest` to use the rest of the list, or `.._` to ignore it",
            ))
        } else {
            None
        };
        match problem {
            Some((message, label, help)) => emitter.emit(ParseError::rule(
                Diagnostic::new(message, span)
                    .with_label(label)
                    .with_help(help),
            )),
            None => rest = name.map(Box::new),
        }
    }
    PatternKind::List {
        items: patterns,
        rest,
    }
}
