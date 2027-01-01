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
| M6h | Command line essentials: `console.printError` writes to stderr; a `Process` capability with `process.setExitCode` (the program runs to its end and exits with the last code set) and `process.run` (no shell; an `Err` in tests and the playground); a `Random` capability (`random.int`, `random.float`) on an xoshiro256** generator seeded by the OS, the browser, or a fixed seed in tests; capability order `Console`, `Files`, `Env`, `Clock`, `Random`, `Process`; stack traces for fatal errors, innermost first, in the CLI, tests and the playground, collected only when the error happens, with direct recursion collapsed, tail calls absent and the size bounded (decision 0030) | done |
| M6i | Network capability and HTTP client: a `Net` capability at the end of the order (`Console`, `Files`, `Env`, `Clock`, `Random`, `Process`, `Net`) with one function, `net.send(request: HttpRequest) -> Result(HttpResponse, String)`, and the stdlib records `HttpRequest`, `HttpResponse` and `HttpMethod` with `pub` constructors; any status is `Ok`, `Err` only when no response came; redirects not followed, a fixed 30-second timeout, text bodies up to 10 MB, certificates always verified against the system's; tests and the playground refuse with an `Err`; `ureq` with rustls and ring in the CLI, not in the WebAssembly build; an HTTP server stays a candidate (decision 0031) | done |
| M6j | `not` before a comparison without parentheses is a parse error with a help (decision 0033), and `decode` is a method, `j.decode()` and `r.decode()`, instead of `json::decode(j)` and `resource::decode(r)` (decision 0034) | done |
| M6k | Capability fakes in tests: a test takes no parameters and builds each capability it uses with a function of the `test` module (`test::console`, `files`, `env`, `clock`, `random`, `process`, `net`), from lists written in the test; `test::output`, `errorOutput` and `exitCode` read what the code did; a call nobody configured fails the test with its stack trace, and an unused exchange, command or random number fails a test that passed; the test versions of the capabilities (fixed clock and seed, refusing `Process` and `Net`) are gone; the same in the CLI and the playground; a `testing/fakes` example and tests for the to-do of `network/httpRequests` (decision 0032) | done |
| M6l | Regular expressions: `regex::pattern`, the one way to build a `Regex`, takes a string literal that the compiler checks (a wrong pattern, or one that is only fixed text, is an error with its position inside the pattern) and embeds, like `resource::load`; `find`, `findAll`, `replace` with a function and `split`, with matches in a `regexMatch::RegexMatch` whose groups are a `List(Option(String))`; the syntax of the Rust `regex` crate (linear time, no backreferences, look-around or named groups, 1 MiB compiled size limit, the same Unicode classes in the CLI and the playground); positions in graphemes; a `Text patterns` category with three examples and the exercises `extractTheNumbers` and `readALogLine` (decision 0036) | done |

## Planned, not scheduled

- **Translations.** Resources are YAML files read at compile time; one file per language
  (`resources/messages/pt.yaml`, `resources/messages/en.yaml`) with the same keys, and the
  compiler checks that every language of a folder has exactly the same keys, so a missing
  translation is a compile error. Interpolation in those texts (`"Hello, {name}"`) is part of
  it. Later: resources, YAML and decoding are in place (decision 0024); the translations themselves are not.

## Open questions

Ideas that are not decided are in [CANDIDATES.md](CANDIDATES.md).
