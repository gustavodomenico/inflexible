//! Blocks and expressions (SPEC 5, grammar 10.3).
//!
//! Operator precedence is written as one parser per level, from the tightest to the loosest:
//! postfix (call, `.field`, `?`) > `not`/`-` > `*` `/` `%` > `+` `-` > comparison > `and`/`or`.

use chumsky::input::Emitter;
use chumsky::prelude::*;

use super::error::ParseError;
use super::pattern::pattern;
use super::{Extra, TokenInput};
use crate::ast::{
    Arm, ArmBody, BinaryOp, Block, ConstructorArgs, Expr, ExprKind, FieldArg, Ident, LambdaParam,
    Line, StringPart, UnaryOp,
};
use crate::diagnostic::Diagnostic;
use crate::span::Span;
use crate::token::TokenKind;

/// A camelCase name.
pub(super) fn lower<'src, I: TokenInput<'src>>() -> impl Parser<'src, I, Ident, Extra> + Clone {
    select! { TokenKind::LowerIdent(name) = e => Ident { name, span: e.span() } }.labelled("a name")
}

/// A PascalCase name.
pub(super) fn upper<'src, I: TokenInput<'src>>() -> impl Parser<'src, I, Ident, Extra> + Clone {
    select! { TokenKind::UpperIdent(name) = e => Ident { name, span: e.span() } }
        .labelled("a capitalized name")
}

/// A line break that separates items.
pub(super) fn newline<'src, I: TokenInput<'src>>() -> impl Parser<'src, I, (), Extra> + Clone {
    select! { TokenKind::Newline { .. } => () }.labelled("end of line")
}

/// `{ expr }` on one line, or a sequence of lines ending with an expression.
pub(super) fn block<'src, I, P>(expr: P) -> impl Parser<'src, I, Block, Extra> + Clone
where
    I: TokenInput<'src>,
    P: Parser<'src, I, Expr, Extra> + Clone + 'src,
{
    let let_line = just(TokenKind::Let)
        .ignore_then(lower())
        .then_ignore(just(TokenKind::Equals))
        .then(expr.clone())
        .map_with(|(name, value), e| Line::Let {
            name,
            value,
            span: e.span(),
        });
    // Recovery covers the line and its line break: a line that parses but is followed by
    // something unexpected (`let a = x +`) is skipped as a whole.
    let line = let_line
        .or(expr.clone().map(Line::Expr))
        .then_ignore(newline())
        .recover_with(via_parser(skip_line().then_ignore(newline()).map_with(
            |(), e| {
                Line::Expr(Expr {
                    kind: ExprKind::Error,
                    span: e.span(),
                })
            },
        )));

    let multi_line = just(TokenKind::LeftBrace)
        .ignore_then(newline())
        .ignore_then(line.repeated().at_least(1).collect::<Vec<_>>())
        .then_ignore(just(TokenKind::RightBrace));
    let one_line = expr
        .delimited_by(just(TokenKind::LeftBrace), just(TokenKind::RightBrace))
        .map(|expr| vec![Line::Expr(expr)]);

    multi_line
        .or(one_line)
        .validate(|lines, e, emitter| into_block(lines, e.span(), emitter))
        .labelled("a block")
}

/// Splits the lines of a block into the leading lines and the resulting expression.
fn into_block(mut lines: Vec<Line>, span: Span, emitter: &mut Emitter<ParseError>) -> Block {
    let result = match lines.pop() {
        Some(Line::Expr(expr)) => expr,
        Some(Line::Let {
            span: let_span,
            name,
            value,
        }) => {
            emitter.emit(ParseError::rule(
                Diagnostic::new("a block must end with an expression", let_span)
                    .with_label("the last line is a `let`")
                    .with_help(format!(
                        "the value of a block is its last line; to return the value, write \
                         `{}` on the next line",
                        name.name
                    )),
            ));
            let result = Expr {
                kind: ExprKind::Error,
                span: let_span,
            };
            lines.push(Line::Let {
                span: let_span,
                name,
                value,
            });
            result
        }
        None => Expr {
            kind: ExprKind::Error,
            span,
        },
    };
    Block {
        lines,
        result: Box::new(result),
        span,
    }
}

/// Error recovery: skips the rest of a line, including any nested brackets, and stops before
/// the line break or the `}` that closes the enclosing block.
fn skip_line<'src, I: TokenInput<'src>>() -> impl Parser<'src, I, (), Extra> + Clone {
    let balanced = recursive(|balanced| {
        let inner = balanced
            .or(any().filter(|token| !is_bracket(token)).ignored())
            .repeated();
        choice((
            inner
                .clone()
                .delimited_by(just(TokenKind::LeftBrace), just(TokenKind::RightBrace)),
            inner
                .clone()
                .delimited_by(just(TokenKind::LeftParen), just(TokenKind::RightParen)),
            inner
                .clone()
                .delimited_by(just(TokenKind::LeftBracket), just(TokenKind::RightBracket)),
            inner.delimited_by(
                just(TokenKind::InterpolationStart),
                just(TokenKind::InterpolationEnd),
            ),
        ))
    });
    balanced
        .or(any()
            .filter(|token| !is_bracket(token) && !matches!(token, TokenKind::Newline { .. }))
            .ignored())
        .repeated()
        .at_least(1)
}

fn is_bracket(token: &TokenKind) -> bool {
    matches!(
        token,
        TokenKind::LeftBrace
            | TokenKind::RightBrace
            | TokenKind::LeftParen
            | TokenKind::RightParen
            | TokenKind::LeftBracket
            | TokenKind::RightBracket
            | TokenKind::InterpolationStart
            | TokenKind::InterpolationEnd
    )
}

/// Suffixes applied to a primary expression.
#[derive(Clone)]
enum Postfix {
    Call(Vec<Expr>),
    Field(Ident),
    Try,
}

/// What follows `module::` in an expression.
enum PathTail {
    Name(Ident),
    Constructor(Ident, ConstructorArgs),
}

pub(super) fn expr<'src, I: TokenInput<'src>>() -> Boxed<'src, 'src, I, Expr, Extra> {
    recursive(|expr| {
        let block = block(expr.clone());

        let literal = select! {
            TokenKind::Int(digits) => ExprKind::Int(digits),
            TokenKind::Float(digits) => ExprKind::Float(digits),
        };

        let string = just(TokenKind::StringStart)
            .ignore_then(
                choice((
                    select! { TokenKind::StringText(text) => StringPart::Text(text) },
                    expr.clone()
                        .delimited_by(
                            just(TokenKind::InterpolationStart),
                            just(TokenKind::InterpolationEnd),
                        )
                        .map(StringPart::Interpolation),
                ))
                .repeated()
                .collect::<Vec<_>>(),
            )
            .then_ignore(just(TokenKind::StringEnd))
            .map(ExprKind::String);

        let field_arg = lower()
            .then_ignore(just(TokenKind::Colon))
            .then(expr.clone())
            .map_with(|(name, value), e| FieldArg {
                name,
                value,
                span: e.span(),
            });
        let copy = just(TokenKind::DotDot)
            .ignore_then(expr.clone())
            .then(
                just(TokenKind::Comma)
                    .ignore_then(field_arg.clone())
                    .repeated()
                    .collect::<Vec<_>>(),
            )
            .then_ignore(just(TokenKind::Comma).or_not())
            .map(|(base, fields)| ConstructorArgs::Fields {
                base: Some(Box::new(base)),
                fields,
            });
        let fields = field_arg
            .separated_by(just(TokenKind::Comma))
            .at_least(1)
            .allow_trailing()
            .collect::<Vec<_>>()
            .map(|fields| ConstructorArgs::Fields { base: None, fields });
        let positional = expr
            .clone()
            .map(|value| ConstructorArgs::Positional(Box::new(value)));
        let constructor_args = choice((copy, fields, positional))
            .delimited_by(just(TokenKind::LeftParen), just(TokenKind::RightParen))
            .or_not()
            .map(|args| args.unwrap_or(ConstructorArgs::None));

        let constructor =
            upper()
                .then(constructor_args.clone())
                .map(|(name, args)| ExprKind::Constructor {
                    module: None,
                    name,
                    args,
                });
        let path_tail = just(TokenKind::ColonColon).ignore_then(choice((
            lower().map(PathTail::Name),
            upper()
                .then(constructor_args)
                .map(|(name, args)| PathTail::Constructor(name, args)),
        )));
        let named = lower()
            .then(path_tail.or_not())
            .map(|(head, tail)| match tail {
                None => ExprKind::Name(head),
                Some(PathTail::Name(name)) => ExprKind::Qualified { module: head, name },
                Some(PathTail::Constructor(name, args)) => ExprKind::Constructor {
                    module: Some(head),
                    name,
                    args,
                },
            });

        let list_item = just(TokenKind::DotDot)
            .or_not()
            .then(expr.clone())
            .map_with(|(spread, value), e| (spread.is_some(), value, e.span()));
        let list = list_item
            .separated_by(just(TokenKind::Comma))
            .allow_trailing()
            .collect::<Vec<_>>()
            .delimited_by(just(TokenKind::LeftBracket), just(TokenKind::RightBracket))
            .validate(|items, _, emitter| into_list(items, emitter));

        let lambda_param = choice((
            lower().map(LambdaParam::Name),
            just(TokenKind::Underscore).map_with(|_, e| LambdaParam::Ignored(e.span())),
        ))
        .labelled("a parameter name or `_`")
        .then(
            just(TokenKind::Colon)
                .ignore_then(super::types::type_expr())
                .map_with(|_, e| e.span())
                .or_not(),
        )
        .validate(|(param, annotation), _, emitter| {
            if let Some(span) = annotation {
                emitter.emit(ParseError::rule(
                    Diagnostic::new("lambda parameters have no type annotation", span)
                        .with_label("remove this annotation")
                        .with_help("the types of lambda parameters are always inferred"),
                ));
            }
            param
        });
        let lambda = just(TokenKind::Fn)
            .ignore_then(
                lambda_param
                    .separated_by(just(TokenKind::Comma))
                    .collect::<Vec<_>>()
                    .delimited_by(just(TokenKind::LeftParen), just(TokenKind::RightParen)),
            )
            .then(block.clone())
            .map(|(params, body)| ExprKind::Lambda { params, body });

        let arm_body = block
            .clone()
            .validate(|block, _, emitter| {
                if !block
                    .lines
                    .iter()
                    .any(|line| matches!(line, Line::Let { .. }))
                {
                    emitter.emit(ParseError::rule(
                        Diagnostic::new(
                            "a `match` arm can only use a block when it has a `let`",
                            block.span,
                        )
                        .with_label("this block has no `let`")
                        .with_help("remove the braces: `pattern -> expression`"),
                    ));
                }
                ArmBody::Block(block)
            })
            .or(expr.clone().map(ArmBody::Expr));
        let arm = pattern()
            .separated_by(just(TokenKind::Comma))
            .at_least(1)
            .collect::<Vec<_>>()
            .then_ignore(just(TokenKind::Arrow))
            .then(arm_body)
            .map_with(|(patterns, body), e| Arm {
                patterns,
                body,
                span: e.span(),
            })
            .then_ignore(newline())
            .recover_with(via_parser(skip_line().then_ignore(newline()).map_with(
                |(), e| Arm {
                    patterns: Vec::new(),
                    body: ArmBody::Expr(Expr {
                        kind: ExprKind::Error,
                        span: e.span(),
                    }),
                    span: e.span(),
                },
            )));
        let match_expr = just(TokenKind::Match)
            .ignore_then(
                expr.clone()
                    .separated_by(just(TokenKind::Comma))
                    .at_least(1)
                    .collect::<Vec<_>>(),
            )
            .then_ignore(just(TokenKind::LeftBrace))
            .then_ignore(newline())
            .then(arm.repeated().at_least(1).collect::<Vec<_>>())
            .then_ignore(just(TokenKind::RightBrace))
            .map(|(subjects, arms)| ExprKind::Match { subjects, arms });

        let empty_parens = just(TokenKind::LeftParen)
            .then(just(TokenKind::RightParen))
            .validate(|_, e, emitter| {
                emitter.emit(ParseError::rule(
                    Diagnostic::new("`()` is not a value", e.span())
                        .with_label("empty parentheses")
                        .with_help("the value that means \"nothing\" is `Unit`"),
                ));
                ExprKind::Error
            });
        let group = expr
            .clone()
            .delimited_by(just(TokenKind::LeftParen), just(TokenKind::RightParen))
            .map(|inner| ExprKind::Group(Box::new(inner)));

        let primary = choice((
            literal,
            string,
            named,
            constructor,
            list,
            lambda,
            match_expr,
            empty_parens,
            group,
        ))
        .map_with(|kind, e| Expr {
            kind,
            span: e.span(),
        })
        .labelled("an expression")
        .boxed();

        let postfix_op = choice((
            expr.clone()
                .separated_by(just(TokenKind::Comma))
                .allow_trailing()
                .collect::<Vec<_>>()
                .delimited_by(just(TokenKind::LeftParen), just(TokenKind::RightParen))
                .map(Postfix::Call),
            just(TokenKind::Dot)
                .ignore_then(lower().labelled("a field name"))
                .map(Postfix::Field),
            just(TokenKind::Question).to(Postfix::Try),
        ));
        let postfix = primary.foldl_with(postfix_op.repeated(), |target, op, e| {
            let kind = match op {
                Postfix::Call(args) => ExprKind::Call {
                    callee: Box::new(target),
                    args,
                },
                Postfix::Field(field) => ExprKind::Field {
                    target: Box::new(target),
                    field,
                },
                Postfix::Try => ExprKind::Try(Box::new(target)),
            };
            Expr {
                kind,
                span: e.span(),
            }
        });

        let unary_op = choice((
            just(TokenKind::Not).to(UnaryOp::Not),
            just(TokenKind::Minus).to(UnaryOp::Negate),
        ));
        let unary = unary_op
            .repeated()
            .foldr_with(postfix, |op, operand, e| Expr {
                kind: ExprKind::Unary {
                    op,
                    operand: Box::new(operand),
                },
                span: e.span(),
            })
            .labelled("an expression")
            .boxed();

        let product = binary_level(
            unary,
            choice((
                just(TokenKind::Star).to(BinaryOp::Multiply),
                just(TokenKind::Slash).to(BinaryOp::Divide),
                just(TokenKind::Percent).to(BinaryOp::Remainder),
            )),
        );
        let sum = binary_level(
            product,
            choice((
                just(TokenKind::Plus).to(BinaryOp::Add),
                just(TokenKind::Minus).to(BinaryOp::Subtract),
            )),
        );

        let comparison_op = choice((
            just(TokenKind::EqualEqual).to(BinaryOp::Equal),
            just(TokenKind::NotEqual).to(BinaryOp::NotEqual),
            just(TokenKind::LessEqual).to(BinaryOp::LessEqual),
            just(TokenKind::Less).to(BinaryOp::Less),
            just(TokenKind::GreaterEqual).to(BinaryOp::GreaterEqual),
            just(TokenKind::Greater).to(BinaryOp::Greater),
        ));
        let comparison = sum
            .clone()
            .then(
                comparison_op
                    .map_with(|op, e| (op, e.span()))
                    .then(sum)
                    .repeated()
                    .collect::<Vec<_>>(),
            )
            .validate(|(first, rest), _, emitter| {
                check_not_before_comparison(&first, &rest, emitter);
                if let [((_, first_op), _), ((_, second_op), _), ..] = rest.as_slice() {
                    emitter.emit(ParseError::rule(
                        Diagnostic::new("comparisons cannot be chained", *second_op)
                            .with_label("second comparison")
                            .with_secondary(*first_op, "first comparison")
                            .with_help("compare twice and join with `and`: `a < b and b < c`"),
                    ));
                }
                fold_binary(first, rest)
            })
            .boxed();

        let logic_op = choice((
            just(TokenKind::And).to(BinaryOp::And),
            just(TokenKind::Or).to(BinaryOp::Or),
        ));
        comparison
            .clone()
            .then(
                logic_op
                    .map_with(|op, e| (op, e.span()))
                    .then(comparison)
                    .repeated()
                    .collect::<Vec<_>>(),
            )
            .validate(|(first, rest), _, emitter| {
                if let Some(((first_op, first_span), _)) = rest.first()
                    && let Some(((other_op, other_span), _)) =
                        rest.iter().find(|((op, _), _)| op != first_op)
                {
                    emitter.emit(ParseError::rule(
                        Diagnostic::new(
                            "`and` and `or` cannot be mixed without parentheses",
                            *other_span,
                        )
                        .with_label(format!(
                            "`{}` mixed with `{}`",
                            other_op.symbol(),
                            first_op.symbol()
                        ))
                        .with_secondary(*first_span, format!("first `{}`", first_op.symbol()))
                        .with_help("add parentheses to show which comes first: `(a and b) or c`"),
                    ));
                }
                fold_binary(first, rest)
            })
    })
    .boxed()
}

/// A left-associative level of binary operators.
fn binary_level<'src, I, P, O>(operand: P, op: O) -> Boxed<'src, 'src, I, Expr, Extra>
where
    I: TokenInput<'src>,
    P: Parser<'src, I, Expr, Extra> + Clone + 'src,
    O: Parser<'src, I, BinaryOp, Extra> + Clone + 'src,
{
    operand
        .clone()
        .foldl_with(op.then(operand).repeated(), |left, (op, right), e| Expr {
            kind: ExprKind::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            },
            span: e.span(),
        })
        .boxed()
}

/// `not` applied to an operand that a comparison follows, without parentheses (SPEC 5.5): it
/// binds tighter, so `not a == b` means `(not a) == b`, which is rarely what it looks like.
fn check_not_before_comparison(
    first: &Expr,
    rest: &[((BinaryOp, Span), Expr)],
    emitter: &mut Emitter<ParseError>,
) {
    let operands = std::iter::once(first).chain(rest.iter().map(|(_, operand)| operand));
    for (operand, ((op, op_span), _)) in operands.zip(rest) {
        if !matches!(
            operand.kind,
            ExprKind::Unary {
                op: UnaryOp::Not,
                ..
            }
        ) {
            continue;
        }
        let better = match op {
            BinaryOp::Equal => "a != b",
            BinaryOp::NotEqual => "a == b",
            BinaryOp::Less => "a >= b",
            BinaryOp::LessEqual => "a > b",
            BinaryOp::Greater => "a <= b",
            _ => "a < b",
        };
        emitter.emit(ParseError::rule(
            Diagnostic::new(
                "`not` cannot be followed by a comparison without parentheses",
                *op_span,
            )
            .with_label(format!("`{}` compares the result of `not`", op.symbol()))
            .with_secondary(operand.span, "`not` applies only to its own operand")
            .with_help(format!(
                "to negate a comparison, write the opposite one (`{better}`) or `not (a {} b)`; \
                 to compare the result of `not`, write `(not a) {} b`",
                op.symbol(),
                op.symbol()
            )),
        ));
    }
}

fn fold_binary(first: Expr, rest: Vec<((BinaryOp, Span), Expr)>) -> Expr {
    rest.into_iter().fold(first, |left, ((op, _), right)| Expr {
        span: left.span.to(right.span),
        kind: ExprKind::Binary {
            op,
            left: Box::new(left),
            right: Box::new(right),
        },
    })
}

/// Builds a list expression, checking that `..` only appears at the end, after at least one
/// element (SPEC 5.7).
fn into_list(items: Vec<(bool, Expr, Span)>, emitter: &mut Emitter<ParseError>) -> ExprKind {
    let count = items.len();
    let mut values = Vec::new();
    let mut rest = None;
    for (index, (spread, value, span)) in items.into_iter().enumerate() {
        if !spread {
            values.push(value);
        } else if index + 1 != count {
            emitter.emit(ParseError::rule(
                Diagnostic::new("`..` must be the last item of a list", span)
                    .with_label("not at the end")
                    .with_help("`[x, ..xs]` puts `x` in front of `xs`; there is no other position"),
            ));
            values.push(value);
        } else if index == 0 {
            emitter.emit(ParseError::rule(
                Diagnostic::new("`..` needs at least one element before it", span)
                    .with_label("nothing before `..`")
                    .with_help("a list with only the items of `xs` is `xs` itself"),
            ));
            values.push(value);
        } else {
            rest = Some(Box::new(value));
        }
    }
    ExprKind::List {
        items: values,
        rest,
    }
}
