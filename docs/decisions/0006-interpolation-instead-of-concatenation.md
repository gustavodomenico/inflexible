# 0006. String interpolation, no concatenation operator

- Status: accepted; replaced in part by [0015](0015-method-calls.md) (a function that takes its
  module's type first is called as a method, so the example is now `"total: {n.toString()}"`, and
  `string::join` became `list::join`, written `parts.join(", ")`), and by
  [0029](0029-leaner-syntax.md) (interpolation accepts any type whose module has a `toString`
  returning `String`, and calls it: `"total: {n}"`)
- Date: 2026-12-30

## Context

Strings can usually be built with `+`, a concat function, a format function or interpolation,
which is four ways to do one thing.

## Decision

- Strings are built only with interpolation: `"total: {int::toString(n)}"`.
- Interpolated expressions must have type `String`; there is no implicit conversion.
- There is no concatenation operator. `string::join` remains for lists of strings.

## Alternatives considered

- **`+` on strings**: rejected, since it competes with interpolation.
- **Multi-line string literals**: rejected; large texts come from resource files (templates and
  localization are future work; see `ROADMAP.md`).

## Consequences

- Joining five strings is one interpolated literal.
- The lexer has to handle nested expressions inside string literals.
