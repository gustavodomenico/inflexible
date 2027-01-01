# <img src="../playground/public/favicon.svg" alt="" width="40" height="40" align="top"> inflexible

A functional, statically typed and fully immutable programming language.
Its central rule: **there is exactly one way to do each thing**. There is no `if` (only
`match`), no loops (only recursion and stdlib functions), no `null` (only `Option`), no
exceptions (only `Result`), no warnings (only errors), and even the formatting is unique.

**Try it in the browser: [inflexible.dev/playground](https://inflexible.dev/playground/)**, a
playground with examples from the first `print` to custom types, errors, dates and tests. The
home page, [inflexible.dev](https://inflexible.dev), explains the idea and has the downloads.

```
pub fn main(console: Console) -> Unit {
  console.print(fib(10).toString())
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
| [ROADMAP.md](ROADMAP.md) | milestones and planned work |
| [CANDIDATES.md](CANDIDATES.md) | ideas not decided yet, open for debate |
| [examples/](../examples/) | example programs, one project per folder, grouped by category |
| [DEPLOY.md](DEPLOY.md) | how the site gets from a push to https://inflexible.dev, and how to cut a release |

## Architecture

```
source -> lexer -> parser -> AST -> resolver -> type checker -> IR -> backend
                                         │                       ├─ tree-walk (now)
                                         └─ names + IR           └─ Rust code (candidate)
```

| Crate | Responsibility |
|---|---|
| `crates/inflexible-syntax` | tokens, lexer, parser, AST with spans, the canonical formatter |
| `crates/inflexible-types` | loading, module and name resolution into the IR, the type checker, the semantic "one way only" rules, stdlib declarations with their signatures |
| `crates/inflexible-eval` | interpreter and stdlib implementations; `Backend` trait shared with a possible Rust code generator |
| `crates/inflexible-cli` | `inflexible` binary (`run`, `test`, `check`, `fmt`, `debug`) |
| `crates/inflexible-wasm` | WebAssembly bindings used by the playground (`check`, `checkProject`, `format`, `run`, `dumpAst`, `version`) |

The resolver (`inflexible-types`) produces an IR in which local values are frame slots and
top-level names are table indices; the interpreter runs it (decision 0014), and a possible
Rust code generator can start from it. The resolver also records what each name means, and the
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
syntax errors) or, with `fmt --check`, a file that is not canonical; `2` a fatal runtime error;
`101` a bug of `inflexible` itself. A program that runs to its end exits with the last code it
set with `process.setExitCode` (`0` if it set none, decision 0030); those codes are the
program's own, and `1`, `2` and `101` only mean the above when the program did not run to its
end.

To have `inflexible` on the `PATH` instead of `cargo run -p inflexible-cli --`:

```sh
cargo install --path crates/inflexible-cli   # installs to ~/.cargo/bin
```

### Running programs and tests

```sh
inflexible run examples/repetition/fibonacci/main.ifx   # prints 55
inflexible run app.ifx one two                          # arguments, read with env.args()
inflexible test examples/types/records                  # runs examples/types/records/tests/
inflexible check examples/types/records                 # every file of the project
inflexible fmt examples                                 # rewrites in canonical form
```

(Without `cargo install`, use `cargo run -p inflexible-cli --` instead of `inflexible`.)

- `run` compiles the project rooted at the file's folder and runs `main`. `console.print` writes
  to stdout and `console.printError` to stderr. A fatal error is reported on stderr with its
  stack trace, innermost call first (decision 0030). `net.send` makes real HTTP requests, with
  the system's certificates and the proxy of `HTTPS_PROXY`/`HTTP_PROXY` (decision 0031).
- `test` runs every public function in `tests/`. A test takes no parameters: it builds each
  capability it uses with a function of the `test` module (`test::console([])`, `test::files`,
  `test::env`, `test::clock`, `test::random`, `test::process`, `test::net`) from lists written in
  the test, and reads what the code did with `test::output`, `test::errorOutput` and
  `test::exitCode` (decision 0032). Nothing is pre-configured and nothing touches the real
  terminal, files, clock, network or programs, so a test gives the same result on every machine,
  in the CLI and in the playground. A call the test did not configure fails the test, with a
  stack trace, and so does an exchange, command or random number that was never used.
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

Published at [inflexible.dev/playground](https://inflexible.dev/playground/) (see
[DEPLOY.md](DEPLOY.md)). It is a
static site: the compiler and the interpreter run in the browser as WebAssembly.

```sh
cd playground
npm install
npm run dev      # serves http://localhost:5173/ (landing page) and /playground/
npm run build    # bundles into playground/dist
```

`scripts/build-site.sh` builds the playground and assembles the whole site (the landing page in
`site/` at the root, the playground under `/playground/`) into `public/`, which is what Firebase
serves.

### Installing a release

```sh
curl -fsSL https://inflexible.dev/install.sh | sh    # macOS and Linux; checks the SHA-256
```

Archives for macOS, Linux and Windows are on the
[releases page](https://github.com/gustavodomenico/inflexible/releases) (how they are made:
[DEPLOY.md](DEPLOY.md)).

### Examples

Small projects in `examples/<category>/<example>/`, each with a `main.ifx`, a `description.html`
and the `output.txt` it must print, and optionally `tests/`. The playground lists them by
category, and `cargo test` runs every one and compares the output. How to write one: [EXAMPLES.md](EXAMPLES.md).

### Exercises

Problems in `exercises/<id>/`, each with a statement, hints, a starter, a reference solution and
tests, shown in the playground by difficulty. `cargo test` checks that the solution passes and the
starter fails. How to write one: [EXAMPLES.md](EXAMPLES.md).
