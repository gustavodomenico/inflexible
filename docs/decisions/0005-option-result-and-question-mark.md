# 0005. `Option`/`Result` instead of null and exceptions; `?` is the only propagation

- Status: accepted
- Date: 2026-12-30

## Context

`null` and exceptions give hidden, untyped ways for a value to be missing or for a function to
fail.

## Decision

- Absence is `Option(T)` (`Some(x)` / `None`); failure is `Result(T, E)` (`Ok(x)` / `Err(e)`).
- The postfix `?` returns early with the failure and otherwise unwraps the value.
- `?` is the only way to propagate a failure. A `match` arm that only rebuilds the failure it
  matched (`Err(e) -> Err(e)`, `None -> None`) is an error, and the compiler suggests `?`.
- There are no exceptions and no `panic`. Only the runtime aborts, on division by zero, stack
  overflow or running out of memory (SPEC 7.3).

## Alternatives considered

- **Allowing both `?` and explicit propagation arms**: rejected, since it gives two ways to
  write the same thing.

## Consequences

- Error types must match exactly; conversions are explicit (`result::mapError`,
  `option::toResult`).
