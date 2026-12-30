# inflexible

A functional, statically typed and fully immutable programming language built for learning.
Its central rule: **there is exactly one way to do each thing**. There is no `if` (only
`match`), no loops (only recursion and stdlib functions), no `null` (only `Option`), no
exceptions (only `Result`), no warnings (only errors), and even the formatting is unique.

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
| [examples/](../examples/) | example programs |

## Status

- [x] Specification, Rust workspace and web playground with syntax highlighting
- [x] Lexer (`inflexible check`, `inflexible debug tokens`)
- [x] Parser (`inflexible debug ast`)
- [x] Live errors in the playground (WebAssembly)
- [x] Tree-walking interpreter (`inflexible run`, `inflexible test`, Run in the playground)
- [x] Method calls for functions that take the module's type first (decision 0015)
- [ ] Type checker (next)

The full list of milestones is in [ROADMAP.md](ROADMAP.md).

## Architecture

```
source -> lexer -> parser -> AST -> resolver/type checker -> typed AST -> backend
                                                                          ├─ tree-walk (now)
                                                                          └─ bytecode VM (later)
```

| Crate | Responsibility |
|---|---|
| `crates/inflexible-syntax` | tokens, lexer, parser, AST with spans |
| `crates/inflexible-types` | module and name resolution, type checker, "one way only" rules |
| `crates/inflexible-eval` | interpreter; `Backend` trait shared with the future VM |
| `crates/inflexible-cli` | `inflexible` binary (`run`, `test`, `check`, `debug`; `fmt` later) |
| `crates/inflexible-wasm` | WebAssembly bindings used by the playground (`check`, `run`, `dumpAst`, `version`) |

The interpreter runs a resolved IR in which local values are frame slots and top-level names are
table indices (decision 0014); the future bytecode compiler can start from the same resolution.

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
| `inflexible check [paths...]` | checks the syntax of `.ifx` files, recursively (default: `.`) |
| `inflexible debug tokens <file>` | prints the tokens of a file |
| `inflexible debug ast <file>` | prints the syntax tree of a file |
| `inflexible --version`, `--help` | version and usage |

Exit codes: `0` success, `1` compile errors or failed tests, `2` a fatal runtime error.
`inflexible fmt` (SPEC 12.1) arrives with the "one way" rules (M6).

To have `inflexible` on the `PATH` instead of `cargo run -p inflexible-cli --`:

```sh
cargo install --path crates/inflexible-cli   # installs to ~/.cargo/bin
```

### Running programs and tests

```sh
cargo run -p inflexible-cli -- run examples/fib.ifx            # prints 55
cargo run -p inflexible-cli -- run examples/main.ifx            # loads user.ifx too
cargo run -p inflexible-cli -- run app.ifx one two             # the program reads them with env::args()
cargo run -p inflexible-cli -- test examples                   # runs examples/tests/
cargo run -p inflexible-cli -- check examples                  # syntax only, for now
cargo run -p inflexible-cli -- debug tokens examples/fib.ifx
cargo run -p inflexible-cli -- debug ast examples/fib.ifx
```

- `inflexible run <file.ifx> [args...]` compiles the project whose root is the folder of the file
  (SPEC 4.1), loading every module it imports, and runs `main`. Exit codes: `0` success, `1`
  compile errors (every file's errors are reported, followed by `found N errors in M files`),
  `2` a fatal runtime error (SPEC 7.3), shown with its location. Until the type checker exists,
  some mistakes it will catch (a value of the wrong type, ...) also stop the program as fatal
  errors, with a note saying so.
- `inflexible test [project]` (default: the current folder) runs every public function of every
  `.ifx` file under `<project>/tests/`, in alphabetical order of file and function, each with
  a fresh host (SPEC 12.2). It prints `PASS`/`FAIL <file> <function>` per test, with the reason
  (and what the test printed) under each failure, then `N passed, M failed`; it exits with `1`
  if a test failed or a test file does not compile.
- Name resolution errors (unknown names, missing modules) are reported by `run` and `test`;
  `check` only checks syntax until the resolver/type checker (M5) exists.
- The interpreter runs on a thread with a 1 GiB stack (address space; memory is used only as
  the stack grows) and allows 50,000 nested non-tail calls; deeper recursion ends in the
  `stack overflow` fatal error. Tail calls do not count.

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
the interpreter's recursion.

### Playground

A browser editor (Monaco) with syntax highlighting, stdlib autocompletion and examples. The front
end and the interpreter run in the browser as WebAssembly:

- errors appear live as red squiggles (hover for the message and help, `F8` jumps to the next);
- the **Problems** tab lists the errors of every file of the example and jumps to them on click;
- the **Syntax tree** tab shows the parsed tree of the current file;
- **Run** (`Ctrl/Cmd + Enter`) sends every file of the example to the interpreter and runs `main`
  of the entry file. The **Output** tab shows what the program printed, its compile errors
  (including cross-module ones such as unknown names) or its fatal error; click a
  `file:line:col` to jump there.

The program runs in a Web Worker (`playground/src/runWorker.ts`, driven by `runner.ts`), so the
page stays responsive: a program that runs for more than 5 seconds is stopped, and the next run
uses a fresh worker. It has no input, no files and no arguments, and allows 200 nested non-tail
calls (the browser's stack is small and cannot be enlarged); deeper recursion ends in the
`stack overflow` fatal error, while tail calls are unlimited.

Live checking looks at each file on its own: errors across modules appear when you click Run.

```sh
cd playground
npm install
npm run dev      # builds the WebAssembly module, then serves http://localhost:5173
npm run build    # builds the WebAssembly module, type checks and bundles into playground/dist
npm run wasm     # rebuilds only the WebAssembly module
```

`?example=<id>` in the URL opens a specific example (`fib`, `fizzBuzz`, `user`, `shapes`).
