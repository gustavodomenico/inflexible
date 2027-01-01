# 0027. Effects and resources

- Status: accepted; replaced in part by [0029](0029-leaner-syntax.md) (`main` and tests take the
  capabilities they use as parameters, in the order `Console`, `Files`, `Env`, `Clock`; `System`,
  its methods and `test::system()` are gone); extended by [0030](0030-command-line-essentials.md)
  (`console.printError`, the `Random` and `Process` capabilities, the order `Console`, `Files`,
  `Env`, `Clock`, `Random`, `Process`) and by [0031](0031-network-and-http-client.md) (the `Net`
  capability, with an HTTP client, at the end of that order)
- Date: 2026-12-31

## Context

The language is functional and immutable (0002), and nearly everything in it is pure: the same
arguments give the same result. What breaks that is anything that depends on, or changes, the
world outside the program. This decision calls that an *effect*. The list is long: files, the
clock, randomness, environment variables and arguments, the console and stdin, the network (an
HTTP server and client), databases (Postgres, MongoDB) and other processes.

Today the question is not answered, only avoided:

- The effects that exist are *free native functions* of the standard library: `io::print`,
  `io::readLine`, `file::read`, `file::write`, `env::args`, `env::variable`, `clock::now` and
  `clock::zone` (SPEC 13.2, host in 0014). Any function may call them. A function that prints,
  or reads the clock, looks like one that does not, and `inflexible test` has to special-case
  them (every test reads the same clock, SPEC 12.2).
- The effects that were kept out are kept out by design. `resource::load` runs at compile time,
  so it stays a constant (0024). Dates are values with the time zone given explicitly and there
  is no `today()` (0017); the clock is the one door, and it is a host function.

A web server (sketched in the roadmap and in `CANDIDATES.md`, with no decision yet) and a
database make the question unavoidable: a request handler reads a database, writes another and
answers, and a program that does this must not look the same as `fib`. Whatever is chosen here
applies to the whole language; an HTTP server is only the first thing that needs it, and gets its
own decision later.

For comparison, Spring Boot lets any method do any effect: a service calls the repository, the
repository calls the database, and dependency injection hands the repository over by magic at
startup. Nothing in a method's signature tells whether it touches the database, and a test must
replace the bean with a mock by a framework mechanism. Inflexible has no reflection and no
injection (0002, "one way"), so if the dependency is going to be handed over, it is handed over
in plain sight.

## Decision

The chosen option is *capability values passed as parameters*. This section and the next two
are the proposal as it was accepted; "As built" at the end records what was implemented and where
it deviates.

- **`main` receives a `System`**, the only way to reach the world. `System` holds only what the
  operating system gives a program: `Console`, `Files`, `Env`, `Clock`, `Random`, `Net` and
  similar. Each is derived from it and passed down explicitly, as an ordinary parameter. A
  function that takes no capability is pure: same input, same output. The signature tells what a
  function touches.
- **`System` is a prelude type**, like `Option` and `Result` (SPEC 3.1): `main` names it without
  an `import`. Its methods live in the stdlib module `system` (as the methods of `Option` live in
  `option`; see "As built"), whose name is reserved like any stdlib module. A method call needs no
  import (0015) and a module is only named before `::`, so a parameter called `system` clashes
  with nothing.
- **A library defines its own context; `System` does not grow with it.** There is no
  `system.postgres()`. `postgres::connect(system.net(), url)` gives a `Postgres`; another
  driver does the same with a type of its own. The library asks for the capability it needs (a
  driver needs the network) and returns a value of its own type. A function that takes only a
  `Postgres` cannot touch the disk or the clock.
- **A capability is a value of a type with no public constructor** (SPEC 4.6): only the module
  that defines it, or the host through `main`, can make one. Having the value is the permission.
- **Capabilities are not data types** (0024): they cannot be serialized or decoded, so a
  connection can never be rebuilt from a JSON document or a resource. The data constraint
  excludes them, as it excludes functions.
- **An effect that can fail returns `Result`** and uses `?`, like everything else (0005).
- **Tests pass fakes**: a fixed clock, an in-memory store. A pure function needs nothing, which
  is most of them.
- **Functional core, imperative shell.** Most code stays as it is today and takes no extra
  parameter. A capability travels only down the call chain of the functions that use it, and a
  lambda captures it like any other variable (SPEC 4.8). Moving a computation out of the shell
  and into a pure function is the way to keep the parameter list short.
- **The type checker needs nothing new** for this version: capabilities are ordinary values of
  ordinary types.

### A sketch

The example below is illustrative. The capability types (`System`, `Postgres`, `Row`), the
`postgres`, `row`, `http::request`, `http::response` and `http` modules and a `main` that takes a
parameter and returns a `Result` **do not exist**; their names and signatures are made up to show
the shape. Everything else follows the rules of the language today. Printing is a capability like
the others: `io::print(text)` becomes `console.print(text)`, with a `Console` that comes from
`system.console()`.

```
// task.ifx: pure, no capability
import row

pub type Task {
  Task(id: Int, title: String, done: Bool)
}

// Reads a task from a database row.
pub fn fromRow(r: Row) -> Result(Task, String) {
  let task = row::decode(r)?
  match task.title.isEmpty() {
    True -> Err("the title is empty")
    False -> Ok(task)
  }
}
```

```
// taskStore.ifx: may use Postgres, nothing else
import postgres
import task

pub fn find(db: Postgres, id: Int) -> Result(Option(Task), String) {
  let rows = db.query("select id, title, done from tasks where id = $1", [id.toString()])?
  match rows.at(0) {
    Some(row) -> Ok(Some(task::fromRow(row)?))
    None -> Ok(None)
  }
}
```

```
// api.ifx: needs the store and the request, and nothing more
import http::request
import http::response
import json
import postgres
import taskStore

pub fn handle(console: Console, db: Postgres, request: Request) -> Response {
  console.print("{request.method} {request.path}")
  match show(db, request.param("id")) {
    Ok(body) -> response::ok(body)
    Err(reason) -> response::failed(reason)
  }
}

fn show(db: Postgres, idText: String) -> Result(String, String) {
  let id = idText.toInt().mapError(fn(e) { "invalid id: {e}" })?
  let found = taskStore::find(db, id)?
  match found {
    Some(t) -> Ok(json::serialize(t))
    None -> Err("task {idText} not found")
  }
}
```

```
// main.ifx: the only place that receives System
import api
import http
import postgres

pub fn main(system: System) -> Result(Unit, String) {
  let console = system.console()
  let db = postgres::connect(system.net(), "postgres://localhost/tasks")?
  console.print("listening on port 8080")
  http::serve(system.net(), 8080, fn(request) { api::handle(console, db, request) })
}
```

Reading the signatures is enough to know that `task::fromRow` is pure, that `taskStore::find`
touches only Postgres, and that `api::handle` touches the console and the database, but not the
disk or the clock. The lambda in `main` captures `console` and `db`. A test of `show` passes a
fake `Postgres`; a test of `task::fromRow` passes nothing. Hello world becomes
`pub fn main(system: System) { system.console().print("hello") }`, and every function that
prints, even to debug, takes a `Console`.

## Alternatives considered

- **A. Free effectful native functions, as `io::print` is today.** The simplest: nothing to
  thread, nothing to learn. It loses because purity is silent (any function may print, read the
  clock or open a socket and its signature says nothing), and because tests need the real
  resource or a special host, as `inflexible test` does for the clock. It wins if programs stay
  small and the effects stay few; it is the status quo, and the cost of a web server and two
  databases is what is being weighed against it.
- **B. An `Effect(T)` return type** that describes an effect for the runtime to execute, like
  Haskell's `IO` or Elm's `Cmd`. No parameter threading, and purity is in the type. It loses for
  now because every effectful function changes its return type, and the language needs a chaining
  form next to `?` to sequence effects (a second propagation operator, against 0005 and "one
  way"). It wins if threading capabilities proves painful and a single chaining form is
  acceptable.
- **C. Effect annotations inferred by the compiler** (`fn report(name: String) -> String uses
  Clock`), in the style of Koka or Unison abilities. The best ergonomics: no parameters, and the
  signature still says what is touched. It loses because it is the biggest new type-system
  feature (effect rows, inference through higher-order functions, generics over effects) for a
  checker that today has local inference only (0018). It wins if the language grows its type
  system for other reasons and the explicit parameters turn out to be noise.
- **D. Ambient or global context, or implicit parameters** (a "current database" in scope).
  Short call sites. It loses because dependencies become hidden, the one thing the proposal
  tries to remove, and because it is a second way to pass a value, against 0021.
- **E. State threaded as a value in and out of a handler**, Elm-style (`update(state, request) ->
  Pair(state, response)`). Pure and trivially testable. It loses because it only fits simple
  in-memory state; a database is not a value that fits in and out of a function.

Choosing capability parameters does not close the door on A, B or C. Moving from A to B or C
stays possible later: if threading parameters proves painful in real programs, the language can
move to an `Effect` type or to inferred annotations, and the compiler takes over the work the
parameters do by hand. This decision should be revisited with evidence from real programs, not
settled on paper.

## What changes

Accepting this decision meant one change that touches the whole repository, because every
program that prints or reads the world is affected.

The four modules that reach the world have **only** effectful functions today (SPEC 13.2), so
they become capabilities and the free functions go away:

| Today | After |
|---|---|
| `io::print(text)` | `console.print(text)` |
| `io::readLine()` | `console.readLine()` |
| `file::read(path)`, `file::write(path, text)` | `files.read(path)`, `files.write(path, text)` |
| `env::args()`, `env::variable(name)` | `env.args()`, `env.variable(name)` |
| `clock::now()`, `clock::zone()` | `clock.now()`, `clock.zone()` |

Each capability is a value that comes from the `System` that `main` receives:
`system.console()`, `system.files()`, `system.env()`, `system.clock()`. The type names
(`Console`, `Files`, `Env`, `Clock`) are final. `resource::load` is not affected: it runs at compile time and stays a constant.

What has to be done:

- **`main`** takes a `System`: `pub fn main(system: System) -> Unit`. `System` is a prelude
  type (SPEC 3.1). A `main` that only needs to print writes
  `system.console().print("hello")`. `env::args()` is no longer a function: the arguments are
  `system.env().args()`.
- **The standard library:** the declarations in `stdlib.rs`, the natives in
  `inflexible-eval/src/stdlib/` and the tables in SPEC 13.2 move from the `io`, `file`, `env` and
  `clock` modules to the methods of the four capability types. The interpreter's `Host` (decision
  0014) sits behind `System`.
- **The language rules:** SPEC 3.1 (`System`), 4.10 (`main` and the arguments) and 4.6 (a
  capability has no public constructor). The data constraint of decision 0024 excludes
  capabilities, as it excludes functions.
- **The type checker** needs nothing new: capabilities are ordinary values of ordinary types.
- **`inflexible test`** keeps its fixed clock (2000-01-01T00:00:00Z, SPEC 12.2), now as the
  `Clock` a test is given instead of a change to a global function.
- **Every program that prints or reads the world:** the examples, the twenty exercises (starter,
  tests and solution), the programs in SPEC 11.1 to 11.4 and the playground's starter code. The
  examples that only use pure functions do not change.
- **The playground** gives `main` a `System` with a console and a clock only. A program that
  asks for files, the environment or the network gets a clear error saying the browser has none.
- **Not part of this change:** the network (`Net`), `http`, `postgres` and the other libraries
  of the sketch. They come in their own decisions, once there is something to serve.

## As built

- **Types.** `System`, `Console`, `Files`, `Env` and `Clock` are prelude types (SPEC 3.1), always
  available without an import, with no constructors: no program can build one, so having one is
  the permission to use it (SPEC 4.6). `Console()` or `System` written in a program is an error
  that says so. The names are final. If the language ever gets a value for an open file, it
  takes a different name (such as `Handle`), so it does not sit next to `Files`.
- **Methods.** `system.console()`, `system.files()`, `system.env()`, `system.clock()`;
  `console.print(text)`, `console.readLine()`; `files.read(path)`, `files.write(path, text)`;
  `env.args()`, `env.variable(name)`; `clock.now()`, `clock.zone()`. Signatures and results are
  those of the free functions they replace. The free functions and the modules `io` and `file`
  are gone; the stdlib modules `system`, `console`, `files`, `env` and `clock` hold the methods
  (like `option` holds those of `Option`), so their names are reserved: a project cannot have a
  module `files.ifx` or `console.ifx`. The rule that a type name means one type in the whole
  program applies to the five names too.
- **Convention for code that prints.** When what is printed takes more than one line
  (formatting, deciding what to print, reuse), the code is a function whose first parameter is
  `console: Console`; when it is one line in a short `each` or `map` callback, it is a lambda that
  captures the `console` (`xs.each(fn(x) { console.print(x.toString()) })`). A helper passed to
  `each` as a lambda only to forward its argument (`fn(x) { printRow(console, x) }`) stays, since
  methods are not values. SPEC 4.10 states it.
- **`main` has one form**, `pub fn main(system: System) -> Unit`. Keeping `main()` for programs
  that need nothing would be two spellings of the entry point, and the rule that the ADR floated
  ("`main` takes a `System` if and only if it uses one") needs no new check: the existing rule
  that a parameter is never unused already makes `main(system: System)` that does not use
  `system` an error, and a program that never uses its `System` does nothing observable, so the
  case has no real use. The error is its own message, "`main` receives a `System` but never uses
  it", whose help shows `let console = system.console()` instead of the generic "remove it". The error for the old signature gives the fix in its help text
  (`pub fn main(system: System) -> Unit`, and the methods to use), and `import io` or
  `import file` says that the modules are gone and what replaces them.
- **Data constraint (0024).** A capability is not a data type: `json::serialize(console)` and a
  record with a `Console` field are errors that say a capability is a permission, not data.
- **Host.** `System` is a value that carries nothing; the interpreter's `Host` (0014) stays where
  it was and every capability method reaches it through the interpreter's context. A program can
  only reach the host through a capability, because the free functions are gone. `run_main`
  creates the `System` and passes it to `main`. The CLI's host is the real terminal, file system,
  environment and clock; the playground keeps the host it had (output in memory, no input, no
  arguments or environment variables, files in memory for one run, the browser's clock), so the
  browser still has no real files, and nothing silently pretends to.
- **Tests.** `test::system()` is a function of the tests-only `test` module that returns a
  `System` (an addition to the ADR). It does not make a different host: `inflexible test` already
  ran every test on a host with the fixed clock (2000-01-01T00:00:00Z, UTC), no arguments, no
  input and captured output (SPEC 12.2), so the value only grants the right to use it. The test
  signature is unchanged, `() -> Result(Unit, String)`, and there is no second one. Files and
  environment variables are the real ones, as before; a test that needs a fake file system or an
  environment has no way to ask for one yet.
- **Methods as values and forwarding lambdas.** `xs.each(console.print)` is not valid (a method
  keeps the prefix and has no value bound to its receiver, 0015); the help of the error says to
  wrap the call in a lambda, `fn(x) { console.print(x) }`. The forwarding-lambda rule (0021) did
  not need to change: it only reports a method called on the lambda's *first parameter*, never
  on a captured value, so that lambda is accepted and is the one way. A fixture and a SPEC
  paragraph (4.8) pin this down.
- **Migration.** Every example, SPEC 11.x, the README, the landing page and the Rust tests were
  rewritten. A helper that prints takes a `Console` as its first parameter; where the helper
  was passed to `each` as a value (`xs.each(printRow)`) it is now called in a lambda that captures
  the console (`xs.each(fn(row) { printRow(console, row) })`), which is the cost the ADR
  predicted. The twenty exercises are pure and needed no change.
- **Deviations from the proposal.** (1) `Console` is a fifth narrow capability next to `Files`,
  `Env` and `Clock` (the ADR's list had it too, "Console" among `Clock`, `Files`, `Env`,
  `Random`, `Net`). (2) The `System` is a token, not a holder of the host: a later decision
  that wants several hosts in one program will have to change that. (3) `test::system()` was not
  in the ADR. (4) `Random`, `Net` and every library capability are not built.
