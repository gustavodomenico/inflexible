//! Top-level declarations (SPEC 10.2): imports, the type, constants and functions.

use chumsky::prelude::*;

use super::error::ParseError;
use super::expr::{block, expr, lower, newline, upper};
use super::types::type_expr;
use super::{Extra, TokenInput};
use crate::ast::{ConstDecl, Constructor, FieldDecl, FnDecl, Ident, Import, Param, TypeDecl};
use crate::ast::{TypeExpr, TypeExprKind};
use crate::diagnostic::Diagnostic;
use crate::span::Span;
use crate::token::TokenKind;

/// One top-level declaration.
#[derive(Debug)]
pub(super) enum Item {
    Import(Import),
    Type(TypeDecl),
    Const(ConstDecl),
    Fn(FnDecl),
}

impl Item {
    pub(super) fn with_doc(mut self, doc: Option<String>) -> Self {
        match &mut self {
            Item::Import(_) => {}
            Item::Type(decl) => decl.doc = doc,
            Item::Const(decl) => decl.doc = doc,
            Item::Fn(decl) => decl.doc = doc,
        }
        self
    }

    /// Position in the required file order: imports, type, constants, functions.
    pub(super) fn group(&self) -> usize {
        match self {
            Item::Import(_) => 0,
            Item::Type(_) => 1,
            Item::Const(_) => 2,
            Item::Fn(_) => 3,
        }
    }

    /// A short span identifying the declaration in error messages.
    pub(super) fn head_span(&self) -> Span {
        match self {
            Item::Import(import) => import.span,
            Item::Type(decl) => decl.name.span,
            Item::Const(decl) => decl.name.span,
            Item::Fn(decl) => decl.name.span,
        }
    }
}

/// A complete declaration, followed by its line break and nothing else.
pub(super) fn item<'src, I: TokenInput<'src>>() -> Boxed<'src, 'src, I, Item, Extra> {
    let expr = expr::<I>();
    let block = block(expr.clone());
    let ty = type_expr::<I>();
    let public = just(TokenKind::Pub).or_not().map(|token| token.is_some());

    let import = just(TokenKind::Import)
        .ignore_then(
            lower()
                .labelled("a module name")
                .separated_by(just(TokenKind::ColonColon))
                .at_least(1)
                .collect::<Vec<_>>(),
        )
        .map_with(|path, e| {
            Item::Import(Import {
                path,
                span: e.span(),
            })
        });

    let type_params = upper()
        .labelled("a type variable")
        .separated_by(just(TokenKind::Comma))
        .at_least(1)
        .collect::<Vec<_>>()
        .delimited_by(just(TokenKind::LeftParen), just(TokenKind::RightParen));
    let field = lower()
        .then_ignore(just(TokenKind::Colon))
        .or_not()
        .then(ty.clone())
        .validate(|(name, ty), e, emitter| {
            let name = name.unwrap_or_else(|| {
                emitter.emit(ParseError::rule(
                    Diagnostic::new("fields need a name", ty.span)
                        .with_label("this field has no name")
                        .with_help("write the field as `name: Type`"),
                ));
                Ident {
                    name: String::new(),
                    span: ty.span,
                }
            });
            FieldDecl {
                name,
                ty,
                span: e.span(),
            }
        });
    let constructor = public
        .clone()
        .then(upper().labelled("a constructor"))
        .then(
            field
                .separated_by(just(TokenKind::Comma))
                .at_least(1)
                .allow_trailing()
                .collect::<Vec<_>>()
                .delimited_by(just(TokenKind::LeftParen), just(TokenKind::RightParen))
                .or_not(),
        )
        .map_with(|((public, name), fields), e| Constructor {
            public,
            name,
            fields: fields.unwrap_or_default(),
            span: e.span(),
        })
        // `pub` is optional: an error before the constructor still asks for a constructor.
        .labelled("a constructor");
    let type_decl = public
        .clone()
        .then_ignore(just(TokenKind::Type))
        .then(upper().labelled("a type name"))
        .then(type_params.or_not())
        .then_ignore(just(TokenKind::LeftBrace))
        .then_ignore(newline())
        .then(
            constructor
                .then_ignore(newline())
                .repeated()
                .at_least(1)
                .collect::<Vec<_>>(),
        )
        .then_ignore(just(TokenKind::RightBrace))
        .map_with(|(((public, name), params), constructors), e| {
            Item::Type(TypeDecl {
                doc: None,
                public,
                name,
                params: params.unwrap_or_default(),
                constructors,
                span: e.span(),
            })
        });

    let annotation = just(TokenKind::Colon).ignore_then(ty.clone()).or_not();
    let const_decl = public
        .clone()
        .then_ignore(just(TokenKind::Let))
        .then(lower())
        .then(annotation.clone())
        .then_ignore(just(TokenKind::Equals))
        .then(expr.clone())
        .validate(|(((public, name), ty), value), e, emitter| {
            let ty = ty.unwrap_or_else(|| {
                emitter.emit(ParseError::rule(
                    Diagnostic::new("constants need a type", name.span)
                        .with_label("no type here")
                        .with_help(format!("write `let {}: Type = ...`", name.name)),
                ));
                missing_type(name.span)
            });
            Item::Const(ConstDecl {
                doc: None,
                public,
                name,
                ty,
                value,
                span: e.span(),
            })
        });

    let param_name = lower().or(just(TokenKind::Underscore).map_with(|_, e| Ident {
        name: "_".to_string(),
        span: e.span(),
    }));
    let param = param_name
        .then(annotation)
        .validate(|(name, ty), e, emitter| {
            if name.name == "_" {
                emitter.emit(ParseError::rule(
                    Diagnostic::new("`_` is only allowed as a lambda parameter", name.span)
                        .with_label("a function parameter needs a name")
                        .with_help(
                            "name the parameter, or remove it if the function does not use it",
                        ),
                ));
            }
            let ty = ty.unwrap_or_else(|| {
                emitter.emit(ParseError::rule(
                    Diagnostic::new("function parameters need a type", name.span)
                        .with_label("no type here")
                        .with_help(format!("write `{}: Type`", name.name)),
                ));
                missing_type(name.span)
            });
            Param {
                name,
                ty,
                span: e.span(),
            }
        });
    let fn_decl = public
        .then_ignore(just(TokenKind::Fn))
        .then(lower().labelled("a function name"))
        .then(
            param
                .separated_by(just(TokenKind::Comma))
                .allow_trailing()
                .collect::<Vec<_>>()
                .delimited_by(just(TokenKind::LeftParen), just(TokenKind::RightParen)),
        )
        .then(
            just(TokenKind::Arrow)
                .ignore_then(ty)
                .map(Ok)
                .or(empty().map_with(|(), e| Err(e.span()))),
        )
        .then(block)
        .validate(
            |((((public, name), params), return_type), body), e, emitter| {
                let return_type = return_type.unwrap_or_else(|span: Span| {
                    emitter.emit(ParseError::rule(
                        Diagnostic::new("functions need a return type", span)
                            .with_label("expected `->` and a type here")
                            .with_help("write `-> Unit` when the function returns nothing useful"),
                    ));
                    missing_type(span)
                });
                Item::Fn(FnDecl {
                    doc: None,
                    public,
                    name,
                    params,
                    return_type,
                    body,
                    span: e.span(),
                })
            },
        );

    choice((import, type_decl, const_decl, fn_decl))
        .labelled("a declaration (`import`, `type`, `let` or `fn`)")
        .then_ignore(newline())
        .then_ignore(end())
        .boxed()
}

fn missing_type(span: Span) -> TypeExpr {
    TypeExpr {
        kind: TypeExprKind::Error,
        span,
    }
}
