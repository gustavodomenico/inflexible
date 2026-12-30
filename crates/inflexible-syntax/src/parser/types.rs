//! Type expressions (SPEC 3.2, 3.3): `Int`, `List(T)`, `fn(Int) -> Bool`.

use chumsky::prelude::*;

use super::error::ParseError;
use super::expr::{lower, upper};
use super::{Extra, TokenInput};
use crate::ast::{Ident, TypeExpr, TypeExprKind};
use crate::diagnostic::Diagnostic;
use crate::token::TokenKind;

pub(super) fn type_expr<'src, I: TokenInput<'src>>() -> Boxed<'src, 'src, I, TypeExpr, Extra> {
    recursive(|ty| {
        let args = ty
            .clone()
            .separated_by(just(TokenKind::Comma))
            .at_least(1)
            .collect::<Vec<_>>()
            .delimited_by(just(TokenKind::LeftParen), just(TokenKind::RightParen));

        // `user::User` and `int` are not valid type names, but they are parsed so the error can
        // say how to write them.
        let prefixed = lower()
            .then(just(TokenKind::ColonColon).ignore_then(upper()).or_not())
            .validate(|(first, name), e, emitter| match name {
                Some(name) => {
                    emitter.emit(ParseError::rule(
                        Diagnostic::new("types are written without a module prefix", e.span())
                            .with_label("remove the prefix")
                            .with_help(format!(
                                "write `{}`: importing `{}` makes its type available by name",
                                name.name, first.name
                            )),
                    ));
                    name
                }
                None => {
                    let capitalized = capitalize(&first.name);
                    emitter.emit(ParseError::rule(
                        Diagnostic::new("type names start with an uppercase letter", first.span)
                            .with_label("this is a value name")
                            .with_help(format!("write `{capitalized}`")),
                    ));
                    Ident {
                        name: capitalized,
                        span: first.span,
                    }
                }
            });

        let named = upper()
            .or(prefixed)
            .then(args.or_not())
            .map(|(name, args)| TypeExprKind::Named {
                name,
                args: args.unwrap_or_default(),
            });

        let function = just(TokenKind::Fn)
            .ignore_then(
                ty.clone()
                    .separated_by(just(TokenKind::Comma))
                    .collect::<Vec<_>>()
                    .delimited_by(just(TokenKind::LeftParen), just(TokenKind::RightParen)),
            )
            .then_ignore(just(TokenKind::Arrow))
            .then(ty)
            .map(|(params, ret)| TypeExprKind::Function {
                params,
                ret: Box::new(ret),
            });

        named
            .or(function)
            .map_with(|kind, e| TypeExpr {
                kind,
                span: e.span(),
            })
            .labelled("a type")
    })
    .boxed()
}

fn capitalize(name: &str) -> String {
    let mut chars = name.chars();
    match chars.next() {
        Some(first) => first.to_ascii_uppercase().to_string() + chars.as_str(),
        None => String::new(),
    }
}
