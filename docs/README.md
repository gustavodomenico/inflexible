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
- [ ] Live errors in the playground (next)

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

### Playground

A browser editor (Monaco) with syntax highlighting, stdlib autocompletion, examples and an output
panel. Execution will work once the interpreter is compiled to WebAssembly; the integration point
is `playground/src/runner.ts`.

```sh
cd playground
npm install
npm run dev      # http://localhost:5173
npm run build    # type check + bundle into playground/dist
```

`?example=<id>` in the URL opens a specific example (`fib`, `fizzBuzz`, `user`, `shapes`).
