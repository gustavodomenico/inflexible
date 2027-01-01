# 0007. Modules are files, one type per module, mandatory imports and prefixes

- Status: accepted; replaced in part by [0015](0015-method-calls.md) (method calls) and
  [0028](0028-stdlib-without-imports.md) (stdlib modules need no import; constructors in
  patterns take no prefix) and [0029](0029-leaner-syntax.md) (a `pub` constructor builds and
  copies values outside its module)
- Date: 2026-12-30

## Context

There should be one place to look for any function and one way to refer to it. Loose functions
that belong to no module, and imports that bring names into scope unqualified, make that harder.

## Decision

- Each `.ifx` file is a module; the file name is the module name.
- A module declares at most one type, plus its constants and functions.
- Imports are mandatory, even for the stdlib, and always import whole modules (`import user`).
- Outside its module, a function or constructor is always written with the module prefix
  (`user::new`); inside it, without.
- `::` separates modules from their members; `.` accesses record fields.
- In type position, names never take a prefix (`User`, never `user::User`).
- Values of a type are built and copied only inside its own module.
- File order: imports, the type, constants, functions.

## Alternatives considered

- **Method syntax** (`"1234".toInt()`): rejected in favour of `int::from("1234")`.
- **Unqualified imports**: rejected, since `new` and `user::new` would both be valid.

## Consequences

- Reading a call always tells which module it comes from.
- Name resolution across files arrives with the type checker (M5).
