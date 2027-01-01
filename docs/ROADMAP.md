# Roadmap

## Milestones

| # | Milestone | Status |
|---|---|---|
| M1 | Lexer: tokens, lexical errors with fixes, `inflexible check`, `inflexible debug tokens` | done |
| M2 | Parser: AST, syntax errors with recovery, structural rules, `inflexible debug ast` | done |
| M3 | WebAssembly build of the front end; live errors in the playground | done |
| M4 | Tree-walking interpreter; the playground's Run button works | done |
| M5 | Module resolution and type checker; method calls resolved at compile time (decision 0015) | done |
| M5a | Name resolution without running: `inflexible check` and the playground's live errors report resolution errors across modules (decision 0016) | done |
| M5b | Static type checker: local inference, method calls resolved from the receiver's type, comparable type variables, type-dependent "one way" rules; type errors in `check`, `run`, `test` and the playground's live errors (decision 0018) | done |
| M5c | Exhaustiveness and reachability of `match`: missing cases (written as patterns) and unreachable arms are compile errors (decision 0020) | done |
| M6a | "One way only" semantic rules: nothing left over (unused `let`s, parameters, pattern bindings, imports, private functions and constants), no shadowing, forwarding lambdas, arms that only propagate a failure, redundant nesting, constant values, the module's type name (decision 0021). `inflexible test` already shipped with M4 | done |
| M6b | Canonical formatting (SPEC 8: indentation, 100 columns, blank lines, trailing commas) checked at compile time in `check`, `run`, `test` and the playground's live errors, `inflexible fmt` and the playground's Format button (decision 0022) | done |
| M6c | `Json` and `Resource` documents: strict YAML subset, JSON parser and serializer, `decode` and `serialize` for data types, compile-time `resource::load` (decision 0024) | done |
| M6d | Playground exercises: an "Exercises" tab with twenty problems ordered by difficulty, a statement, hints, hidden cases, a per-case test report and a step limit for programs run as exercises (decision 0025) | done |
| M6e | Landing page at `inflexible.dev/` (the playground moves to `/playground/`), `inflexible --version`, a release workflow that builds the binary for macOS, Linux and Windows on a version tag, and `install.sh` (decision 0026). The first release, v0.1.0, was published: the workflow run succeeded, produced six assets, and `install.sh` was verified against it | done |
| M6f | Effects as capability values: `main(system: System)` is the only entry point, and `Console`, `Files`, `Env` and `Clock` come from the `System` (`system.console().print(...)`), replacing the free functions `io`, `file`, `env` and `clock`; capabilities are not data; `test::system()` gives tests a `System` with the fixed clock; every example, the SPEC and the landing page migrated (decision 0027) | done |
| M6g | Leaner syntax: interpolation calls the `toString` of the value's module; `main` and tests ask for the capabilities they use as parameters (`main(console: Console, clock: Clock)`), and `System` is gone; `pub` constructors, with functions that only forward to a constructor made an error; `result::isOk`, `pair::new` and `entry::new` removed (decision 0029) | done |

## Planned, not scheduled

- **Stack traces for fatal errors.** A fatal error (SPEC 7.3) shows only where it happened.
  It should also show the calls that led there, innermost first ("called from `report` at
  main.ifx:7:10"), in the CLI and in the playground (with links to the lines). Since decision
  0019 the pending calls live in the interpreter's own stack, so the trace is collected only
  when the error happens and costs nothing otherwise. Recursion is collapsed ("`sum` at
  main.ifx:12:14, repeated 1,999,990 times"); tail calls reuse their frame and do not appear,
  which the error text should not hide. Errors returned as values (`Err` and `?`) get no trace:
  their context is added with `mapError`. Part of the debugging and instrumentation work.

- **Translations.** Resources are YAML files read at compile time; one file per language
  (`resources/messages/pt.yaml`, `resources/messages/en.yaml`) with the same keys, and the
  compiler checks that every language of a folder has exactly the same keys, so a missing
  translation is a compile error. Interpolation in those texts (`"Hello, {name}"`) is part of
  it. Later: resources, YAML and decoding are in place (decision 0024); the translations themselves are not.

## Open questions

Ideas that are not decided are in [CANDIDATES.md](CANDIDATES.md).
