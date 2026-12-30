# 0003. `match` is the only branching construct

- Status: accepted
- Date: 2026-12-30

## Context

Most languages offer `if`, `else if`, ternaries, `switch` and guards to express the same idea:
choosing a value based on a condition.

## Decision

- `match` is the only branching construct. It takes one or more subjects
  (`match a, b { ... }`).
- There are no guards; conditions are matched on `True`/`False`.
- A `match` nested directly in an arm that could be a multi-subject `match` is an error.
- `match` must be exhaustive.

## Alternatives considered

- **`if` as sugar for `match` on `Bool`**: rejected, since it would be a second way.
- **Guards** (`x if x > 0 ->`): rejected, since they overlap with matching on a condition.

## Consequences

- Conditions read as `match x > 0 { True -> ... False -> ... }`.
- The parser reports `if` with a hint to use `match` (SPEC 9).
