# 0012. Hand-written lexer, chumsky parser, codespan-reporting diagnostics

- Status: accepted
- Date: 2026-12-30

## Context

The front end needs precise, friendly error messages and must keep going after the first error,
so that a file with three mistakes shows all three.

## Decision

- **Lexer: hand-written.** It needs fine control over string interpolation, over newlines that
  only count in some contexts, and over validating canonical number literals.
- **Parser: chumsky 0.14** (the stable line, not `1.0.0-alpha`). Each grammar rule is a small
  combinator, and chumsky has built-in error recovery.
- **Diagnostics: `codespan-reporting` 0.13 in the CLI.** The syntax crate produces structured
  `Diagnostic`s with no rendering, so the CLI renders them with codespan-reporting and the
  playground (M3) converts them to Monaco markers.

## Alternatives considered

- **Hand-written recursive-descent parser**: more control, but more code to write.
- **`ariadne` for diagnostics**: similar output; codespan-reporting was chosen.

## Consequences

- There is one source of error messages for the terminal and the browser.
- Operator precedence is written as explicit levels, without chumsky's `pratt` feature.
