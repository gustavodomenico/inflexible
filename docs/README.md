# inflexible

A functional, statically typed and fully immutable programming language built for learning.
Its central rule: **there is exactly one way to do each thing**. There is no `if` (only
`match`), no loops (only recursion and stdlib functions), no `null` (only `Option`), no
exceptions (only `Result`), no warnings (only errors), and even the formatting is unique.

```
import int
import io

pub fn main() -> Unit {
  io::print(int::toString(fib(10)))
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
- [ ] Tree-walking interpreter (next)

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
| `crates/inflexible-cli` | `inflexible` binary (`run`, `check`, `fmt`, `test`) |
| `crates/inflexible-wasm` | WebAssembly bindings used by the playground (`check`, `dumpAst`, `version`) |

The typed AST resolves variables to slots, so the future bytecode compiler can reuse the same
structure.

## Development

Requires Rust (via [rustup](https://rustup.rs)) and Node.js.

```sh
cargo build --workspace
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all --check
cargo run -p inflexible-cli -- --version
```

### Building the WebAssembly module

The playground uses the front end compiled to WebAssembly. One-time setup (the CLI version must
match the `wasm-bindgen` crate in `Cargo.lock`):

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.131 --locked
```

Then run `scripts/build-wasm.sh` (from any directory). It builds `crates/inflexible-wasm` with the
size-optimized `wasm` profile and writes the bindings to `playground/src/wasm/` (git-ignored).

### Playground

A browser editor (Monaco) with syntax highlighting, stdlib autocompletion and examples. The front
end runs in the browser as WebAssembly:

- errors appear live as red squiggles (hover for the message and help, `F8` jumps to the next);
- the **Problems** tab lists the errors of every file of the example and jumps to them on click;
- the **Syntax tree** tab shows the parsed tree of the current file;
- **Run** reports compile errors; running programs arrives with the interpreter (M4), through
  `playground/src/runner.ts`.

Each file is checked on its own: there are no cross-module checks yet.

```sh
cd playground
npm install
npm run dev      # builds the WebAssembly module, then serves http://localhost:5173
npm run build    # builds the WebAssembly module, type checks and bundles into playground/dist
npm run wasm     # rebuilds only the WebAssembly module
```

`?example=<id>` in the URL opens a specific example (`fib`, `fizzBuzz`, `user`, `shapes`).
