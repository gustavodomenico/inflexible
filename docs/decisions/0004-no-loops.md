# 0004. No loops: recursion and list functions

- Status: accepted
- Date: 2026-12-30

## Context

Loops (`for`, `while`, `loop`) need mutable state to be useful, which conflicts with full
immutability (0002). A counted loop was considered.

## Decision

- There are no loop statements.
- Repetition is either recursion, with guaranteed tail calls, or the stdlib:
  `list::each`, `list::map`, `list::filter`, `list::fold` and `list::range` (which covers the
  counted loop).

## Alternatives considered

- **A counter loop**: rejected in favour of `list::range` with `list::each`/`list::fold`.

## Consequences

- Interpreters and the VM must implement proper tail calls.
- `fold` is the language's name for what other languages call `reduce`.
