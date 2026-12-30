# 0013. Syntax error recovery per top-level declaration and per line

- Status: accepted
- Date: 2026-12-30

## Context

A file with several mistakes should report all of them in one run, without a cascade of
follow-up errors caused by the first one.

## Decision

- Before parsing, the tokens are split into top-level declarations: a new one starts at every
  `import`, `pub`, `fn`, `type` or `let` in column 1. Canonical formatting (0008) guarantees
  that nothing else starts in column 1. Each declaration is parsed on its own.
- Inside blocks and `match` expressions, a line that fails to parse is skipped up to its line
  break (respecting nested brackets), and parsing continues with the next line.
- Rules that the grammar alone cannot express (chained comparisons, `and` mixed with `or`, `..`
  placement, missing types, a block arm without `let`...) are checked while parsing, and their
  errors carry a `help` text with the fix.
- `inflexible check` drops syntax errors in a declaration that already has a lexical error,
  since they are almost always a consequence of it.

## Alternatives considered

- **Relying only on chumsky's recovery strategies**: it was harder to control, and one
  error could swallow the declarations after it.

## Consequences

- One error per broken line at most, and broken declarations never hide the others.
- A declaration with a syntax error is missing from the AST, so later stages (type checker,
  interpreter) should only run on files without syntax errors.
