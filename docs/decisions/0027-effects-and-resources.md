# 0027. Effects and resources

- Status: proposed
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

This is a proposal; it is not approved. The recommended option is *capability values passed as
parameters*.

- **`main` receives a `System`**, the only way to reach the world. Every other capability is
  derived from it (`Clock`, `Files`, `Env`, `Random`, `Console`, `Net`, and so on) and passed
  down explicitly, as an ordinary parameter. A function that takes no capability is pure: same
  input, same output. The signature tells what a function touches.
- **Libraries add their own capability types**, created from `System`:
  `postgres::connect(system, url)` gives a `Postgres`, `mongo::connect(system, url)` a `Mongo`.
  A function that takes only a `Postgres` cannot touch MongoDB, the disk or the clock.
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

The example below is illustrative. The capability types (`System`, `Postgres`, `Mongo`), the
`postgres`, `mongo`, `http::request`, `http::response` and `http` modules and a `main` that
takes a parameter and returns a `Result` **do not exist**; their names and signatures are made
up to show the shape. Everything else follows the rules of the language today: `task.ifx` and
the `find` logic in `taskStore.ifx` were checked with the CLI, using plain `Json` rows instead
of a database.

```
// task.ifx: pure, no capability
import json

pub type Task {
  Task(id: Int, title: String, done: Bool)
}

// Reads a task from a database row.
pub fn fromJson(j: Json) -> Result(Task, String) {
  let task = json::decode(j)?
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
    Some(row) -> Ok(Some(task::fromJson(row)?))
    None -> Ok(None)
  }
}
```

```
// audit.ifx: may use Mongo, nothing else
import mongo
import task

pub fn record(log: Mongo, action: String, t: Task) -> Result(Unit, String) {
  log.insert("audit", "{action} {t.title}")
}
```

```
// api.ifx: needs both stores and the request, and nothing more
import audit
import http::request
import http::response
import json
import mongo
import postgres
import taskStore

pub fn handle(db: Postgres, log: Mongo, request: Request) -> Response {
  match show(db, log, request.param("id")) {
    Ok(body) -> response::ok(body)
    Err(reason) -> response::failed(reason)
  }
}

fn show(db: Postgres, log: Mongo, idText: String) -> Result(String, String) {
  let id = idText.toInt().mapError(fn(e) { "invalid id: {e}" })?
  let found = taskStore::find(db, id)?
  match found {
    Some(t) -> {
      audit::record(log, "read", t)?
      Ok(json::serialize(t))
    }
    None -> Err("task {idText} not found")
  }
}
```

```
// main.ifx: the only place that receives System
import api
import http
import mongo
import postgres
import system

pub fn main(system: System) -> Result(Unit, String) {
  let db = postgres::connect(system, "postgres://localhost/tasks")?
  let log = mongo::connect(system, "mongodb://localhost/audit")?
  http::serve(system, 8080, fn(request) { api::handle(db, log, request) })
}
```

Reading the signatures is enough to know that `task::fromJson` is pure, that
`taskStore::find` touches only Postgres, and that `api::handle` touches both databases and not
the disk or the clock. The lambda in `main` captures `db` and `log`. A test of `show` passes a
fake `Postgres` and a fake `Mongo`; a test of `task::fromJson` passes nothing.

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

## Consequences

- **`main`'s signature gains a parameter**, `main(system: System)`. Whether `main()` stays valid
  for programs that need no capability is open: allowing both is cheap for pure programs, but it
  is two spellings of the entry point, against "one way". The recommendation is to allow both
  only if a single rule explains the choice ("`main` takes a `System` if and only if it uses
  one", enforced by the compiler); if that rule needs an exception, the answer is one signature
  and a cost for every hello world.
- **Every current example that uses `io::print` is affected**, as are the exercises, the SPEC
  examples (11.1 to 11.4) and the playground's starter code, unless `io::print` is kept (first
  open question).
- **Higher-order functions with effectful lambdas** need the capability captured by the lambda,
  as `main` does in the sketch. `xs.each(fn(x) { console.print(x) })` works with the stdlib as
  it is, since `each` takes a function that returns `Unit`; an effect that can fail
  (`Result`) needs a helper that stops at the first `Err`, which does not exist yet.
- **The type checker needs nothing new** for this version. The data-type constraint (0024) must
  exclude capabilities, as it excludes functions; that is the one change.
- **The playground needs a `System` it can provide**: the console only. There are no files,
  sockets or databases in the browser, so programs that connect to something cannot run there,
  and a capability the playground cannot provide must be a clear error, not a silent failure.
- **`inflexible test` must provide fake capabilities** instead of a fixed clock built into the
  host (SPEC 12.2). How a test makes one is an open question.
- **Host.** The `Host` trait of 0014 stays, but it sits behind `System` instead of behind free
  functions: `system` is the value that carries the host's capabilities into the program.
- **Documents to update if accepted**: SPEC 4.10 (entry point), 12.2 (tests), 13.2 (`io`,
  `file`, `env`, `clock`, and the data-type list), 0017's description of the clock as a free
  function, and the examples.

## Open questions

Not decided here:

- **What happens to `io::print`.** It becomes `console.print(...)` with a `Console` derived from
  `System`; or it stays as a declared exception, so hello world costs nothing; or `main` keeps an
  implicit console. Each has a cost: the first adds a parameter to every program that prints,
  the second makes a hole in the rule that a function without a capability is pure, the third
  needs a rule for who gets the console.
- **How a test makes a fake `Postgres`.** A native opaque type with a test constructor, or a
  record of functions the user fills in (`Postgres(query: fn(...) -> ...)`). The second is
  easy to write, but it makes a capability an ordinary record that anyone can build (the
  opposite of "no public constructor") and holds functions, which the data constraint excludes.
- **SQL.** Whether it stays plain text (as in the sketch, with positional parameters) or gets
  help from the compiler, and how rows decode into types with the same `decode` as JSON (0024).
- **Transactions across two stores**, such as the Postgres write and the Mongo audit above.
- **Who closes connections**, and when: at the end of `main`, by a scope, or by a function.
- **Sharing a capability between concurrent requests**, which depends on the concurrency model
  (the language has none yet).
- **How narrow capabilities should be**: one `System`, a few (`Files`, `Net`, `Clock`), or one
  per operation. Narrower is safer and more verbose.
- **Whether `main` may return a `Result`**, as the sketch does, and how the exit code works for
  an `Err` (a message on stderr and a non-zero code, probably).
- **What subset the playground provides.**

## Next decisions

Each one depends on this decision and is not designed here:

- **HTTP server types**: `Request`, `Response` and a handler `Request -> Response`, and the
  client side.
- **JSON bodies**: reuse 0024 (`fromJson` and `json::serialize`) for requests and responses.
- **State and persistence**: where a program keeps state between requests, and the relation with
  databases and with Elm-style state (alternative E).
- **Concurrency**: how requests run together, and what that means for sharing a capability.
