# <img src="../playground/public/favicon.svg" alt="" width="40" height="40" align="top"> inflexible

A functional, statically typed and fully immutable programming language.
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
- [x] `Json` and `Resource` documents: JSON and strict YAML parsing, `decode` and `serialize` for
  data types, `resource::load` checked at compile time (decision 0024)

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
inflexible run examples/repetition/fibonacci/main.ifx   # prints 55
inflexible run app.ifx one two                          # arguments, read with env::args()
inflexible test examples/types/records                  # runs examples/types/records/tests/
inflexible check examples/types/records                 # every file of the project
inflexible fmt examples                                 # rewrites in canonical form
```

(Without `cargo install`, use `cargo run -p inflexible-cli --` instead of `inflexible`.)

- `run` compiles the project rooted at the file's folder and runs `main`.
- `test` runs every public function in `tests/`, with the clock fixed at 2000-01-01T00:00:00Z UTC.
- `check` reports every compile error without running anything: syntax, names, types, `match`
  coverage, the "one way" rules (decision 0021) and formatting (SPEC 8). `run` and `test` refuse
  a program that has any.
- `fmt` keeps comments and never rewrites a file with syntax errors; `--check` only lists files.
- Up to 2,000,000 nested non-tail calls (decision 0019); tail calls are unlimited.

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

Published at [inflexible.dev](https://inflexible.dev) (see [DEPLOY.md](DEPLOY.md)). It is a
static site: the compiler and the interpreter run in the browser as WebAssembly.

- Examples by category, each with its description and expected output; edits are kept in the
  browser until **Reset**.
- Live errors as you type, the same as `inflexible check`, across every file of the example.
- **Run** (`Ctrl/Cmd + Enter`), **Format** (`Shift+Alt+F`), and the **Problems** and
  **Syntax tree** tabs. Programs run in a Web Worker and stop after 5 seconds.
- `?example=types/records` in the URL opens an example.

```sh
cd playground
npm install
npm run dev      # serves http://localhost:5173
npm run build    # bundles into playground/dist
```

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
