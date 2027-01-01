# 0014. Tree-walking interpreter design

- Status: accepted; replaced in part by [0016](0016-resolution-in-the-types-crate.md) (where
  loading and resolution live, natives referenced by index) and by
  [0019](0019-interpreter-frames-on-the-heap.md) (tail calls and the depth limit: frames on the
  heap, one limit for every host) and in part by [0027](0027-effects-and-resources.md) (the host is
  reached through capability values, not free functions); a `Float` also has one zero:
  `-0.0` is made `0.0` wherever a float is made (SPEC 3.5)
- Date: 2026-12-30

## Context

M4 makes programs run before the type checker exists (M5). The interpreter has to give
guaranteed tail calls (0004), arbitrary precision integers, persistent immutable collections and
fatal errors that point at the source, in the terminal and in the browser (WebAssembly).

## Decision

- **Pipeline.** `load` parses the entry file and every imported module, then lowers the AST to
  an IR where every name is resolved: locals are frame slots, top-level items are indices into
  the program's tables, and natives are static references. Resolution errors (unknown names,
  modules that are not imported, private members, unknown fields, constructing a type outside
  its module...) are compile errors reported per file before anything runs.
- **Values.** `Int` is a `BigInt`; `List`, `Dict` and `Set` are persistent structures (`imbl`);
  larger values are shared with `Rc`. Floats are always finite: an operation that would produce
  NaN or infinity is a fatal error.
- **Tail calls.** A call in tail position returns a pending call instead of performing it, and
  the caller loops. Only non-tail calls use Rust stack and count towards `max_depth`; past it, the
  run aborts with the fatal error "stack overflow".
- **`?`** travels up as an early return and stops at the function boundary (a lambda is its own
  function).
- **Standard library.** The whole v1 stdlib (SPEC 13) is implemented in Rust behind a small
  native interface (`NativeModule`, `Context`), instead of partly in inflexible as SPEC 13.3
  describes. `resource` is not implemented yet: it needs compile-time embedding.
- **Host.** Programs reach the outside world only through a `Host` trait: the CLI uses the real
  terminal and file system, the playground an in-memory host. In the browser, programs run in a
  Web Worker with a time limit, so an infinite loop cannot freeze the page.
- **Errors before M5.** Mistakes the type checker will catch (wrong operand types, a
  non-exhaustive `match`, wrong arity) surface at run time as fatal errors marked `internal`.

## Alternatives considered

- **Interpreting the AST directly**, resolving names at run time: simpler, but resolution errors
  would only appear when the code runs, and every variable lookup would search by name.
- **Writing part of the stdlib in inflexible now**: postponed until the type checker can check
  it; moving pure functions (`option`, `result`, parts of `list`) to inflexible is a candidate
  (`CANDIDATES.md`).

## Consequences

- The IR is the starting point of the bytecode VM (M7).
- The `Program` holds no `Rc`, so it can be loaded once and run many times, or on another thread.
- Deep non-tail recursion is limited by `max_depth`, which the CLI and the WebAssembly build set
  according to their stack sizes.
