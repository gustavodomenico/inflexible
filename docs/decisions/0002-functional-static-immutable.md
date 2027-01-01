# 0002. Functional, statically typed and fully immutable

- Status: accepted; replaced in part by [0029](0029-leaner-syntax.md) (a constructor marked `pub`
  builds and copies values outside its module)
- Date: 2026-12-30

## Context

Mutation and dynamic typing each add a second way to do things: changing a value or creating a
new one, checking types at run time or at compile time. The syntax should stay readable for
someone coming from mainstream languages, which ruled out a Lisp-like syntax.

## Decision

- Static types. Function signatures are always annotated; `let`s and lambda parameters are
  inferred.
- Every value is immutable. A type's values are built and copied only inside its own module.
- No shadowing: a name cannot be bound again in the same function, not even in inner scopes.
- The syntax is close to Gleam: `fn`, `let`, `match`, braces and newlines.

## Alternatives considered

- **Functional-imperative** with mutable locals: rejected, since it gives two ways to update
  state.
- **Clojure-style syntax**: rejected as too hard to read.

## Consequences

- Updating a value means building a new one through its module's functions.
- No aliasing bugs; the future VM can share values freely.
