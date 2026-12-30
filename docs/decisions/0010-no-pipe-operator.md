# 0010. No pipe operator

- Status: accepted
- Date: 2026-12-30

## Context

A pipe operator (`x |> f`) is a second syntax for calling a function (`f(x)`).

## Decision

There is no `|>`. Function calls are always `f(x)`; intermediate results are named with `let`.

## Alternatives considered

- **Pipe as the only call syntax for data-first functions**: rejected; plain calls are more
  familiar and work everywhere.

## Consequences

- Long chains become a sequence of `let`s, which names each step.
- The lexer reports `|>` with a hint to use a call.
