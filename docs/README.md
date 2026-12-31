# <img src="../playground/public/favicon.svg" alt="" width="40" height="40" align="top"> inflexible

A functional, statically typed and fully immutable programming language built for learning.
Its central rule: **there is exactly one way to do each thing**. There is no `if` (only
`match`), no loops (only recursion and stdlib functions), no `null` (only `Option`), no
exceptions (only `Result`), no warnings (only errors), and even the formatting is unique.

**Try it in the browser: [inflexible.dev](https://inflexible.dev)**, a playground with examples
from the first `print` to custom types, errors, dates and tests.

```
import io

pub fn main() -> Unit {
  io::print(fib(10).toString())
}

pub fn fib(n: Int) -> Int {
  fibStep(n, 0, 1)
}

fn fibStep(n: Int, a: Int, b: Int) -> Int {
  match n {
    0 -> a
    _ -> fibStep(n - 1, b, a + b)
  }
}
```

| Document | Content |
|---|---|
| [SPEC.md](SPEC.md) | the full language definition |
| [decisions/](decisions/) | why each design decision was made |
| [ROADMAP.md](ROADMAP.md) | milestones and open questions |
| [examples/](../examples/) | example programs, one project per folder, grouped by category |
| [DEPLOY.md](DEPLOY.md) | how the playground gets from a push to https://inflexible.dev |

## Status

- [x] Specification, Rust workspace and web playground with syntax highlighting
- [x] Lexer (`inflexible check`, `inflexible debug tokens`)
- [x] Parser (`inflexible debug ast`)
- [x] Live errors in the playground (WebAssembly)
- [x] Tree-walking interpreter (`inflexible run`, `inflexible test`, Run in the playground)
- [x] Method calls for functions that take the module's type first (decision 0015)
- [x] Name resolution without running: `inflexible check` and live errors across modules
  (decision 0016)
- [x] Static type checker: type errors in `inflexible check`, `run`, `test` and the playground's
  live errors (decision 0018)
- [x] Exhaustiveness of `match`: a `match` that misses a case or has an arm that can never match
  is a compile error (decision 0020)
- [x] "One way only" semantic rules: unused names, imports and private declarations, shadowing,
  lambdas that only forward their arguments, arms that only propagate a failure (decision 0021)
- [x] Canonical formatting checked at compile time, `inflexible fmt` and the playground's
  Format button (decision 0022)

The full list of milestones is in [ROADMAP.md](ROADMAP.md).

## Architecture

```
source -> lexer -> parser -> AST -> resolver -> type checker -> IR -> backend
                                         │                       ├─ tree-walk (now)
                                         └─ names + IR           └─ bytecode VM (later)
```

| Crate | Responsibility |
|---|---|
| `crates/inflexible-syntax` | tokens, lexer, parser, AST with spans, the canonical formatter |
| `crates/inflexible-types` | loading, module and name resolution into the IR, the type checker, the semantic "one way only" rules, stdlib declarations with their signatures |
| `crates/inflexible-eval` | interpreter and stdlib implementations; `Backend` trait shared with the future VM |
| `crates/inflexible-cli` | `inflexible` binary (`run`, `test`, `check`, `fmt`, `debug`) |
| `crates/inflexible-wasm` | WebAssembly bindings used by the playground (`check`, `checkProject`, `format`, `run`, `dumpAst`, `version`) |

The resolver (`inflexible-types`) produces an IR in which local values are frame slots and
top-level names are table indices; the interpreter runs it (decision 0014), and the future
bytecode compiler can start from it. The resolver also records what each name means, and the
type checker reads that table while it checks the syntax tree, so every error points at what was
written (decision 0018). The "one way" rules that need scopes (shadowing, unused locals) live in
the resolver; those that need the method each call resolves to (unused private declarations and
imports, forwarding lambdas) run right after the type checker (decision 0021). `check` and `run`
share the same loader, resolver and type checker (decision 0016), so they report the same errors.
The loader also compares every file that parses with its canonical text, from the formatter of
`inflexible-syntax` (decision 0022), so layout errors come from the same place everywhere.

## Development

Requires Rust (via [rustup](https://rustup.rs)) and Node.js.

```sh
cargo build --workspace
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all --check
cargo run -p inflexible-cli -- --version
```

### CLI

| Command | What it does |
|---|---|
| `inflexible run <file.ifx> [args...]` | runs `main`; the project root is the folder of the file |
| `inflexible test [project]` | runs the tests in `<project>/tests/` (default: the current folder) |
| `inflexible check [path]` | reports every compile error without running anything (default: `.`) |
| `inflexible fmt [--check] [path]` | rewrites files in canonical form (default: `.`); `--check` only lists those that are not |
| `inflexible debug tokens <file>` | prints the tokens of a file |
| `inflexible debug ast <file>` | prints the syntax tree of a file |
| `inflexible --version`, `--help` | version and usage |

Exit codes: `0` success; `1` compile errors, failed tests, a file `fmt` cannot format (it has
syntax errors) or, with `fmt --check`, a file that is not canonical; `2` a fatal runtime error.

To have `inflexible` on the `PATH` instead of `cargo run -p inflexible-cli --`:

```sh
cargo install --path crates/inflexible-cli   # installs to ~/.cargo/bin
```

### Running programs and tests

```sh
cargo run -p inflexible-cli -- run examples/repetition/fibonacci/main.ifx   # prints 55
cargo run -p inflexible-cli -- run examples/types/records/main.ifx         # loads user.ifx too
cargo run -p inflexible-cli -- run app.ifx one two                         # the program reads them with env::args()
cargo run -p inflexible-cli -- test examples/types/records                 # runs examples/types/records/tests/
cargo run -p inflexible-cli -- check examples/types/records                # every file of the project
cargo run -p inflexible-cli -- check examples/types/records/main.ifx       # main.ifx and what it imports
cargo run -p inflexible-cli -- fmt examples/types/records                  # rewrites every file in canonical form
cargo run -p inflexible-cli -- fmt --check examples                        # lists files that are not canonical
cargo run -p inflexible-cli -- debug tokens examples/repetition/fibonacci/main.ifx
cargo run -p inflexible-cli -- debug ast examples/repetition/fibonacci/main.ifx
```

- `inflexible run <file.ifx> [args...]` compiles the project whose root is the folder of the file
  (SPEC 4.1), loading every module it imports, and runs `main`. Exit codes: `0` success, `1`
  compile errors (every file's errors are reported, followed by `found N errors in M files`),
  `2` a fatal runtime error (SPEC 7.3), shown with its location. A fatal error that the
  compiler is meant to prevent (the interpreter's safety net, such as a `match` with no arm for
  a value) comes with a note saying it is a bug in inflexible.
- `inflexible test [project]` (default: the current folder) runs every public function of every
  `.ifx` file under `<project>/tests/`, in alphabetical order of file and function, each with
  a fresh host whose clock reads 2000-01-01T00:00:00Z in UTC (SPEC 12.2). It prints `PASS`/`FAIL <file> <function>` per test, with the reason
  (and what the test printed) under each failure, then `N passed, M failed`; it exits with `1`
  if a test failed or a test file does not compile.
- `inflexible check [path]` reports syntax, import, name resolution and type errors (unknown
  names, modules that are not imported, private members, `user::contact(u)` instead of
  `u.contact()`, `1 + 2.0`, a wrong argument, a method the value's type does not have, `?` with
  the wrong error type, a `match` that misses a case or has an arm that can never match, ...)
  and the "one way" rules (decision 0021): an unused `let`, parameter, pattern binding or
  import, a private function or constant nothing public reaches, a lambda parameter that should
  be `_`, a name bound again while it is in scope, a lambda that only forwards its arguments
  (`fn(n) { n.toString() }` instead of `int::toString`), an arm that only propagates a failure
  (`Err(e) -> Err(e)` instead of `?`), a `match` nested in every arm of another on the same
  expression, a constant computed by a call, and a module's type not named after the module.
  It also reports every file that is not in canonical form (SPEC 8): where it differs, what is
  expected there ("expected 2 spaces of indentation", "a blank line is expected between
  declarations", "this line is 112 columns long; the limit is 100"...), at most three differences
  per file, after the file's other errors, and only for files without syntax errors. It
  reports them without running anything, then `found N errors in M files` (exit code `1`) or
  `checked N files: no errors`. A folder (default: the current one) is a project root: every
  `.ifx` file under it is checked, `tests/` included, even files no `main` imports. A file is
  checked with the modules it imports; its folder is the project root (for a test file, the
  folder that contains `tests/`). `run` and `test` report the same errors, from the same resolver
  and type checker, and do not run a program that has any.
- `inflexible fmt [--check] [path]` rewrites a file, or every `.ifx` file under a folder (default:
  the current one), in the canonical form of SPEC 8, which depends only on the program: spaces,
  indentation, line breaks, blank lines and trailing commas are decided by the formatter, and
  comments are kept. It prints the files it rewrote, then `N files checked, M rewritten`. A file
  with syntax errors is never rewritten: its errors are reported and the exit code is `1`. With
  `--check` nothing is written: it lists `not formatted: <file>` for each file that is not
  canonical and exits with `1` if there is any (for CI), or prints `checked N files: all
  formatted`.
- The interpreter keeps its call frames on the heap, so it allows 2,000,000 nested non-tail
  calls, the same as the playground (decision 0019); deeper recursion ends in the
  `stack overflow` fatal error. Tail calls do not count. Native functions that call back into
  the program, such as the comparison function of `list::sort`, can be nested 200 deep. It runs
  on a thread with a 256 MiB stack (address space; memory is used only as the stack grows) for
  what still recurses natively: those callbacks, parsing, and comparing or printing deeply nested
  values.

### Building the WebAssembly module

The playground uses the front end compiled to WebAssembly. One-time setup (the CLI version must
match the `wasm-bindgen` crate in `Cargo.lock`):

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.131 --locked
```

Then run `scripts/build-wasm.sh` (from any directory). It builds `crates/inflexible-wasm` with the
size-optimized `wasm` profile and writes the bindings to `playground/src/wasm/` (git-ignored).
`.cargo/config.toml` gives the WebAssembly module a 4 MiB shadow stack (the default is 1 MiB), for
what still recurses natively (native callbacks, parsing, comparing or printing nested values).

### Playground

A browser editor (Monaco) with syntax highlighting, stdlib autocompletion and examples, published
at [inflexible.dev](https://inflexible.dev). It is a static site: the front end and the
interpreter run in the browser as WebAssembly, with no server. Every push to `main` tests the
workspace and deploys it to Firebase Hosting (`.github/workflows/deploy-playground.yml`); see
[DEPLOY.md](DEPLOY.md).

- the sidebar lists the examples grouped by category (categories fold with a click, or with the
  arrow keys); the panel next to it shows the selected example's description and its expected
  output, and the editor opens its files with the entry, `main.ifx`, first. Edits are kept in the
  browser per file until **Reset**, or until the example itself changes;

- errors appear live as red squiggles (hover for the message and help, `F8` jumps to the next):
  syntax, resolution and type errors across the files of the example (unknown names, missing
  imports, `1 + 2.0`, a wrong argument, a method the value does not have, a `match` that misses
  a case, an unused name, a lambda that only forwards its arguments...) and formatting errors,
  checked together as you type. A formatting error has a "Format the file" quick fix
  (`Ctrl/Cmd + .`);
- **Format** (`Shift+Alt+F`, Monaco's "Format Document") rewrites the open file in canonical form,
  as `inflexible fmt` does; a file with syntax errors is left as it is;
- the **Problems** tab lists the errors of every file of the example and jumps to them on click;
- the **Syntax tree** tab shows the parsed tree of the current file;
- **Run** (`Ctrl/Cmd + Enter`) sends every file of the example to the interpreter and runs `main`
  of the entry file. The **Output** tab shows what the program printed, its compile errors
  (including cross-module ones such as unknown names and type errors) or its fatal error; click a
  `file:line:col` to jump there.

The program runs in a Web Worker (`playground/src/runWorker.ts`, driven by `runner.ts`), so the
page stays responsive: a program that runs for more than 5 seconds is stopped, and the next run
uses a fresh worker. It has no input, no files and no arguments, reads the browser's clock and
time zone (`clock::now()`, `clock::zone()`), and allows 2,000,000 nested non-tail calls, the same
as the CLI: the interpreter keeps its frames on the heap, not on the browser's small stack
(decision 0019). Deeper recursion ends in the `stack overflow` fatal error, while tail calls are
unlimited.

Live checking runs the WebAssembly `checkProject` on every file of the example 250 ms after the
last keystroke in any of them, so an edit in `user.ifx` updates the errors of `main.ifx` too. It
reports the same errors as `inflexible check`, type, `match`, "one way" and formatting errors
included; checking an example takes well under a millisecond on average (about 1 ms for the
largest).

```sh
cd playground
npm install
npm run dev      # builds the WebAssembly module, then serves http://localhost:5173
npm run build    # builds the WebAssembly module, type checks and bundles into playground/dist
npm run wasm     # rebuilds only the WebAssembly module
```

`?example=<category>/<example>` in the URL opens a specific example, e.g.
`?example=basics/helloWorld` (the default), `?example=repetition/fizzBuzz` or
`?example=types/records`; selecting an example updates the URL, so it can be shared.

### Examples

Every example is a small project of its own in `examples/<category>/<example>/`:

- `main.ifx`, the entry, with `pub fn main() -> Unit`; other modules next to it, and tests in
  `tests/` (SPEC 12.2) if the example has any;
- `description.html`, a trusted HTML fragment shown in the playground: a `<p>` saying what the
  program does, then `<h2>What to notice</h2>` and a `<ul>`;
- `output.txt`, exactly what `main` prints.

`examples/index.json` lists the categories and their examples, in sidebar order, with their
titles. To add an example, create its folder with those three files and add it to `index.json`:
the playground finds the files by glob, so no TypeScript changes. `cargo test` checks that
`index.json` and the folders match, runs every example's `main.ifx` comparing stdout with
`output.txt`, runs every example's tests, checks that every `.ifx` file is in canonical form
(write examples, then run `inflexible fmt` on them), and snapshots the tokens and syntax tree of every
`.ifx` file (new snapshots are created with `INSTA_UPDATE=always cargo test`; review them). Each
example folder is a separate project, so check them one at a time
(`inflexible check examples/<category>/<example>`); type names only need to be unique within an
example.
