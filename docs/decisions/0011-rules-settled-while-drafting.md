# 0011. Rules settled while drafting the spec

- Status: accepted; `io::print` and `io::readLine` (rule 9) became `console.print` and
  `console.readLine` in [0027](0027-effects-and-resources.md); the open note on `not` (see
  Consequences) was settled by [0033](0033-not-before-a-comparison.md)
- Date: 2026-12-30

## Context

While writing `SPEC.md`, some rules were not discussed one by one and were settled by applying
"one way only". They were listed for review and accepted.

## Decision

1. Integers have no leading zeros; floats have no trailing zeros in the fractional part (`1.5`,
   never `1.50`).
2. `let` binds a single name; there is no destructuring in `let`.
3. A `match` arm accepts a block only when it has at least one `let`.
4. Constructor patterns list every field (`_` to ignore); prelude constructors are positional
   (`Some(x)`); floats are not patterns.
5. `<`, `<=`, `>`, `>=` only work on `Int` and `Float`; everything else uses `compare` and
   `order::Order`.
6. In type position, names never take a prefix (`User`, never `user::User`).
7. `[..xs]` is an error: at least one element is required before `..`.
8. `Dict` uses `entry::Entry(K, V)` instead of pairs, because there are no tuples.
9. `io::print` always ends with a newline; `io::readLine` returns `Option` (now
   `console.print` and `console.readLine`, decision 0027).
10. Following the `to`/`from` convention, transformations that keep the type do not use `to`:
    `string::uppercase`, not `string::toUpper`.
11. Unused lambda parameters are named `_`. Top-level functions do not accept `_`: an unused
    parameter in a top-level function is an error.

## Consequences

- One drafting note was still open: the precedence of `not` relative to comparisons. Decision
  0033 settled it: `not` before a comparison without parentheses is an error.
