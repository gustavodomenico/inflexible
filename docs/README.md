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

- Examples by category, each with its description and expected output; edits are kept in the
  browser until **Reset**.
- Live errors as you type, the same as `inflexible check`, across every file of the example.
- **Run** (`Ctrl/Cmd + Enter`), **Format** (`Shift+Alt+F`), and the **Problems** and
  **Syntax tree** tabs. Programs run in a Web Worker and stop after 5 seconds.
- **Run tests** (`Shift+Ctrl/Cmd + Enter`), next to Run, for an example that has a `tests/` folder:
  it runs every test of every test file of the example, as `inflexible test` does, on the text in
  the editor, and shows the report in the **Tests** tab.
- `?example=types/records` in the URL opens an example.
- **Exercises** (decision 0025): the second tab of the sidebar, fifty-three problems in one list
  ordered by difficulty. The editor has the starter code; the statement, hints and a test report
  are on the side. Progress is kept in `localStorage`. `?exercise=doubleIt` opens one.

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

Every example is a small project of its own in `examples/<category>/<example>/`:

- `main.ifx`, the entry, with `pub fn main(console: Console) -> Unit` (taking the capabilities it
  uses, SPEC 4.10); other modules next to it, and tests in
  `tests/` (SPEC 12.2) if the example has any;
- `description.html`, a trusted HTML fragment shown in the playground: a `<p>` saying what the
  program does, then `<h2>What to notice</h2>` and a `<ul>`;
- `output.txt`, exactly what `main` prints to stdout;
- `errors.txt`, only if `main` writes to stderr (`console.printError`): exactly what it writes;
- `exit.txt`, only if the run does not end normally with code 0: `exited with code N`, or the
  fatal error and its stack trace as the playground shows them
  (`fatal error: division by zero at main.ifx:14:3`, then one line per call).

The examples run `main` on an in-memory host, so the clock and the random numbers are fixed, a
request gets an `Err`, and the expected output is always the same; in the playground the clock
and the random numbers are real. The tests of an example build their own fake capabilities
(`test::console`, `test::net`...), so they do not depend on that host.

`examples/index.json` lists the categories and their examples, in sidebar order, with their
titles. To add an example, create its folder with those files and add it to `index.json`:
the playground finds the files by glob, so no TypeScript changes. `cargo test` checks that
`index.json` and the folders match, runs every example's `main.ifx` comparing stdout, stderr and
how it ends with those files, runs every example's tests, checks that every `.ifx` file is in
canonical form (write examples, then run `inflexible fmt` on them), and snapshots the tokens and syntax tree of every
`.ifx` file (new snapshots are created with `INSTA_UPDATE=always cargo test`; review them). Each
example folder is a separate project, so check them one at a time
(`inflexible check examples/<category>/<example>`); type names only need to be unique within an
example.

### Exercises

Every exercise is a folder `exercises/<id>/`, listed in `exercises/index.json` in the order the
playground shows (by difficulty: `warmUp` (shown as "Very easy"), `easy`, `medium`, `hard`):

- `statement.html`: the statement, with `<h2>Examples</h2>` and a `<ul>` of sample calls and
  results. It describes the problem, never the technique or the stdlib function;
- `starter.ifx`: the file the person edits, which compiles and fails at least one test;
- `tests.ifx`: the test cases; `solution.ifx`: the reference solution;
- `hints.html`: one to three hints, each an `<li>` of an `<ol>`.

The index has, for each exercise, `id` (the folder), `title`, `difficulty`, `module` and `topic`.
The topic is only for our coverage checks; the playground never reads it. `module` is the name of
the person's module: the playground and `cargo test` build a project of `<module>.ifx` (the
starter or the solution) and `tests/<module>Test.ifx` (`tests.ifx`), so `tests.ifx` imports
`<module>` (the `test` module, like all the stdlib, needs no import). A module's type has the module's name (SPEC 4.1), so an exercise that
defines `Tree` has the module `tree`.

Cases are written like any test (SPEC 12.2): `pub fn name() -> Result(Unit, String)` with
`test::equal` (an exercise about code that takes a capability can build the fake it needs with
`test::console`, `test::net` and the others). Two conventions give them more to show:

- a test whose name starts with `hidden` is a hidden case: the report shows hidden cases as a
  count ("4 hidden cases passed"), and in full only when one fails;
- the `//` comment above a test says what it calls (`// double(21)`); the report shows it as the
  case's input.

Each case runs with a limit of 5,000,000 interpreter steps (`RunOptions::max_steps`), so a loop
that never ends fails its test. The folders do not form a project, so `inflexible check` cannot
check them in place: `cargo test -p inflexible-wasm` builds the project of each exercise, checks
it (formatting included), runs the solution against the tests (all must pass) and the starter
(at least one must fail), and checks `index.json` against the folders. To add an exercise,
create the folder with those files, add it to the index, and run `inflexible fmt exercises`.
