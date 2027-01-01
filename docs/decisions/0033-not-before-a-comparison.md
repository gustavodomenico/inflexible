# 0033. `not` followed by a comparison needs parentheses

- Status: accepted
- Date: 2027-01-01

## Context

The precedence table of SPEC 5.5 puts `not` above the comparisons, like the unary minus, so
`not a == b` means `(not a) == b`. Python readers, and anyone who reads `not` as "the
negation of what follows", expect `not (a == b)`. With an `Int` the mistake is a type error
that the checker reports, but on two `Bool`s both readings are well typed:

```
pub fn differ(a: Bool, b: Bool) -> Bool {
  not a == b
}
```

This compiles today and means `(not a) == b`, which is `a != b` by luck, while a reader
expecting `not (a == b)` gets the opposite result. Decision 0011 noted the question, and
`docs/CANDIDATES.md` held it open until the examples and exercises could show how often the
rule bites. None of them writes `not` before a comparison.

## Decision

- The precedence table of SPEC 5.5 does not change: `not` and the unary minus stay at the top.
- `not` applied to an operand that a comparison operator (`==`, `!=`, `<`, `<=`, `>`, `>=`)
  follows, without parentheses, is a compile error, like mixing `and` with `or` without
  parentheses. It is reported while parsing, with the other rules that the grammar alone cannot
  express (decision 0013), and the error carries a `help`.
- The help gives the better spelling: the opposite comparison (`a != b` for `==`, `a == b` for
  `!=`, `a >= b` for `<`, `a > b` for `<=`, `a <= b` for `>`, `a < b` for `>=`), `not (a == b)`
  to negate the result of the comparison, or `(not a) == b` when comparing the result of `not`
  is really what is meant.
- `not (a == b)` and `(not a) == b` stay valid, and so does `a == not b`: only the operand that
  a comparison follows is checked.

## Alternatives considered

- **Put `not` below the comparisons**, so `not a == b` means `not (a == b)` as in Python: `not`
  would then bind looser than `-` and `*`, unlike the unary minus, and the table of SPEC 5.5
  would gain an exception that every reader must learn. It also changes what programs that
  compile today mean, silently.
- **Keep the rule and the silent reading**, relying on the type error: it does not protect
  `Bool` comparisons, which are the case where both readings compile.
- **A warning**: there are no warnings in the language (decision 0008).

## Consequences

- One reading of `not a == b` is left: none. The two meanings must be written, and neither can
  be confused with the other.
- The precedence table, the type checker and the interpreter are untouched; the change is one
  check in the parser, with its tests.
- No example, exercise or test wrote `not` before a comparison, so nothing else changes. The
  syntax tree snapshots do not change either.
