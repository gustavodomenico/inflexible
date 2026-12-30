# Roadmap

## Milestones

| # | Milestone | Status |
|---|---|---|
| M1 | Lexer: tokens, lexical errors with fixes, `inflexible check`, `inflexible debug tokens` | done |
| M2 | Parser: AST, syntax errors with recovery, structural rules, `inflexible debug ast` | done |
| M3 | WebAssembly build of the front end; live errors in the playground | done |
| M4 | Tree-walking interpreter; the playground's Run button works | done |
| M5 | Module resolution and type checker; method calls resolved at compile time (decision 0015) | in progress |
| M5a | Name resolution without running: `inflexible check` and the playground's live errors report resolution errors across modules (decision 0016) | done |
| M6 | "One way only" semantic rules, `inflexible fmt`, `inflexible test` | |
| M7 | Bytecode VM | |

## Open questions

- **Precedence of `not`.** The approved table puts `not` above comparisons, so `not x == y`
  means `(not x) == y`. It may be better below comparisons, as in Python.
- Templates in resource files, and localization (translations).
- Property-based testing.
- Compilation: C, Cranelift, LLVM, WebAssembly, or `inflexible build` bundling the interpreter
  with the program.
- Constraints on generics (traits, interfaces): probably never, since passing functions covers
  the use case.
- Packages and external dependencies (and, with them, a manifest file).
