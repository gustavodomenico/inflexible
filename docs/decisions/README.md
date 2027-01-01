# Design decisions

`SPEC.md` says **what** the language is. The files in this folder record **why**: the context
behind each relevant decision, the alternatives that were considered and the trade-offs that
were accepted.

## How it works

- One decision per file, numbered in order: `NNNN-short-title.md`.
- A decision is never rewritten after it is accepted. If it changes, a new decision replaces it,
  and the old file gets `Status: replaced by NNNN`.
- Any change to `SPEC.md` that comes from a design trade-off goes in the same commit as its
  decision. Small fixes (typos, examples) only touch `SPEC.md`.

Template:

```markdown
# NNNN. Title

- Status: accepted
- Date: YYYY-MM-DD

## Context
## Decision
## Alternatives considered
## Consequences
```

## Index

| # | Decision |
|---|---|
| [0001](0001-rust-and-tree-walking-interpreter.md) | Rust implementation, tree-walking interpreter first, bytecode VM later |
| [0002](0002-functional-static-immutable.md) | Functional, statically typed and fully immutable |
| [0003](0003-match-is-the-only-branching.md) | `match` is the only branching construct |
| [0004](0004-no-loops.md) | No loops: recursion and list functions |
| [0005](0005-option-result-and-question-mark.md) | `Option`/`Result` instead of null and exceptions; `?` is the only propagation |
| [0006](0006-interpolation-instead-of-concatenation.md) | String interpolation, no concatenation operator |
| [0007](0007-modules-are-files.md) | Modules are files, one type per module, mandatory imports and prefixes |
| [0008](0008-only-errors-and-canonical-format.md) | No warnings, nothing unused, canonical formatting enforced |
| [0009](0009-naming-conventions.md) | camelCase/PascalCase, no `_`, acronyms as words, `to`/`from` conversions |
| [0010](0010-no-pipe-operator.md) | No pipe operator |
| [0011](0011-rules-settled-while-drafting.md) | Rules settled while drafting the spec |
| [0012](0012-front-end-libraries.md) | Hand-written lexer, chumsky parser, codespan-reporting diagnostics |
| [0013](0013-error-recovery-per-declaration.md) | Syntax error recovery per top-level declaration and per line |
| [0014](0014-tree-walking-interpreter-design.md) | Tree-walking interpreter: resolved IR, trampolined tail calls, native stdlib, host |
| [0015](0015-method-calls.md) | Method calls for functions that take the module's type first |
| [0016](0016-resolution-in-the-types-crate.md) | Loading and name resolution live in the types crate, shared by `check` and `run` |
| [0017](0017-dates-and-times.md) | Dates and times: one type per concept, explicit time zones |
| [0018](0018-static-type-checker.md) | Static type checker on the syntax tree: names resolved once, local inference, comparable type variables |
| [0019](0019-interpreter-frames-on-the-heap.md) | Interpreter frames on the heap: non-tail recursion limited by memory, the same in every host |
| [0020](0020-match-exhaustiveness-and-reachability.md) | Exhaustiveness and reachability of `match`: Maranget's usefulness, missing cases written as patterns, unreachable arms are errors |
| [0021](0021-one-way-semantic-rules.md) | The "one way" semantic rules: nothing left over (private declarations included), no shadowing, forwarding lambdas, propagating arms, redundant nesting, constant values |
| [0022](0022-canonical-formatting.md) | Canonical formatting checked at compile time: a layout that depends only on the program, errors that explain the differences, `inflexible fmt` |
| [0023](0023-pairs-zip-padding-and-weekday-names.md) | `pair`, `list::zip`, `indexed`, `takeWhile`/`dropWhile`, `string::padStart`/`padEnd` and `weekday::toString`; no inclusive range and no local-time `toLocalString` |
| [0024](0024-json-and-yaml-resources.md) | `Json` and `Resource` documents, read into a type by `fromJson`/`fromResource` with automatic decoding inside its module; compact JSON; resources are strict-subset YAML checked at compile time |
| [0025](0025-playground-exercises.md) | Playground exercises: one flat list ordered by difficulty (no themes), statement, starter, visible and hidden tests run in the browser, hints and solution unlocked by attempts, local progress |
| [0026](0026-landing-page-and-binary-releases.md) | Landing page at `/` with the playground under `/playground/`, plain static HTML; binaries published as GitHub Releases by tag, with a one-line `install.sh`; no signing at first |
| [0027](0027-effects-and-resources.md) | Effects and resources: capability values passed as parameters, `main` receives a `System`; a function with no capability is pure; `io::print` becomes `console.print` |
| [0028](0028-stdlib-without-imports.md) | Stdlib modules need no import (importing one is an error); constructors in patterns are written without a prefix and found from the type matched; packages stay a candidate |
| [0029](0029-leaner-syntax.md) | Leaner syntax: interpolation calls the `toString` of the value's module; `main` and tests ask for the capabilities they use as parameters, and `System` is gone; `pub` constructors, and functions that only forward to a constructor are errors; `result::isOk`, `pair::new` and `entry::new` removed |
| [0030](0030-command-line-essentials.md) | Command line essentials: `console.printError`, a `Process` capability (exit code set with `setExitCode`, other programs with `run`, no shell), a `Random` capability, and stack traces for fatal errors |
| [0031](0031-network-and-http-client.md) | Network capability and HTTP client: a `Net` capability with one function, `net.send(HttpRequest)`; any status is `Ok(HttpResponse)` and `Err` only when no response came; no redirects followed, a fixed 30-second timeout, text bodies up to 10 MB, the system's certificates; tests and the playground refuse; `ureq` with rustls and ring, not in the WebAssembly build; an HTTP server stays a candidate |
| [0032](0032-capability-mocks-in-tests.md) | Capability fakes in tests: a test builds each capability it uses with one `test::` function (`test::console`, `files`, `env`, `clock`, `random`, `process`, `net`) from lists of entries written in the test, nothing pre-configured; an unconfigured call fails the test and an unused expected call too; the test versions and test parameters are removed; the same in the CLI and the playground |
| [0033](0033-not-before-a-comparison.md) | `not` followed by a comparison without parentheses is an error (`not a == b` would mean `(not a) == b`), with a help that gives `a != b`, `not (a == b)` or `(not a) == b`; the precedence table does not change |
| [0034](0034-decode-is-a-method.md) | `decode` is a method, `j.decode()` and `r.decode()`: its first parameter has the module's type (rule 4.3); the target type still comes from the result and only the module that defines it may decode; `json::decode(j)` is the usual method error |
| [0035](0035-http-server.md) | HTTP server: an `HttpServer` capability (eighth, after `Net`) with one function, `server.serve(address, state, handler)`, where the handler is `fn(S, HttpRequest) -> Pair(S, HttpResponse)` (a fold over the requests: state goes in and out, `Unit` when there is none); one request at a time; the address is `host:port` and required; fixed limits, a `400` for malformed requests that never reach the handler, a fatal error in a handler is a `500` and the server goes on (the program exits with 2 when it stops); stopped by a signal, `serve` returns `Ok(state)` and the exit code is the program's own; tests call the handler, and where no port can be opened `serve` answers `Err`; `hyper` (HTTP/1, on a runtime inside the server thread) and `ctrlc` for signals, none of it compiled into the WebAssembly build; routing and a layer above `serve` are a later decision |
| [0036](0036-regular-expressions.md) | Regular expressions: a `regex` module with `Regex` and `RegexMatch`; `regex::pattern` is the one way to build a `Regex`, with a string literal checked at compile time (a wrong pattern, or one that is only fixed text, is an error; no run-time builder); the syntax of the Rust `regex` crate (linear time, no backreferences, look-around or named groups, inline flags, 1 MiB compiled size limit); string literals unchanged (`"\\d\{2,3}"`); `find`, `findAll`, `replace` with a function, `split`, groups as `List(Option(String))`, no `hasMatch`; positions in graphemes, matches inside a cluster are skipped; pure; about +150 KB compressed in the WebAssembly build |
| [0037](0037-helper-functions-in-the-stdlib.md) | Helper functions are allowed in the standard library: a function that is a simple combination of others may be added, one decision at a time and with one name; "one way" is about constructs and types, not helpers; a module has the functions of its own type (a `Queue` built on a `List` has its own module, `List` gets no queue functions); nothing is added yet |
| [0038](0038-bytes.md) | The `Bytes` type and module (proposed): a type of its own, compact, of values 0 to 255 (not a `List(Int)` and no `Byte` type), with `empty`, `length`, `isEmpty`, `at`, `slice`, `append`, `toList`, `fromList` and `toString` (a `Result`, strict UTF-8) in `bytes` and `toBytes` in `string`; no literal, not serialized, no stream, nothing that reads or writes the world changes yet |
