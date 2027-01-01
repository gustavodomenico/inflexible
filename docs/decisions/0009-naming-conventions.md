# 0009. camelCase/PascalCase, no `_`, acronyms as words, `to`/`from` conversions

- Status: accepted
- Date: 2026-12-30

## Context

Naming styles (`snake_case`, `camelCase`, `HTTPClient` or `HttpClient`) and conversion names
(`parse`, `toInt`, `fromString`) are a common source of inconsistency.

## Decision

- Values, functions and modules use camelCase; types and constructors use PascalCase.
- Identifiers cannot contain `_` or two uppercase letters in a row (`userId`, `HttpClient`).
- Conversions are `to` and `from` in the module of the type that owns them: `int::toString`
  (`n.toString()`) and `string::toInt` (`text.toInt()`), with `fromX` for a source type that is
  not the module's own (`zone::fromString`, SPEC 3.4). There is no `parse`. (The first draft of
  this line showed `int::from`, a name that never existed.)
- Predicates start with `is` or `has`. Functions take the data they operate on first.
- Transformations that keep the type do not use `to`: `string::uppercase`.

## Alternatives considered

- **snake_case**: rejected by preference.
- **Allowing acronyms** (`userID`): rejected, since there would be two spellings per acronym.

## Consequences

- The lexer reports violations and suggests the corrected name.
