# 0035. HTTP server

- Status: accepted
- Date: 2027-01-01
- Extends: [0027](0027-effects-and-resources.md), [0031](0031-network-and-http-client.md) (an
  eighth capability, `HttpServer`, at the end of the order, and the request and response types
  of the client used for incoming requests)

## Context

After 0031 a program can call an API but cannot be one. The candidate "An HTTP server" listed
what had to be decided first: concurrency, state between requests in a language without
mutation (0027, alternative E), how a `main` that never returns is stopped and with what exit
code, and how tests reach a server without a port. This decision answers them for a first
version, with the smallest design that works. How to write an API on top of it (routing, JSON
bodies, validation) is not decided here; it is a later decision.

What shapes the answers is what the language already is:

- Sending requests and opening a port are different permissions (0027, SPEC 4.6): a program that
  only checks a website should not be able to listen, and one that only listens should not be
  able to call other machines unless `main`'s signature says so.
- Everything is immutable (0002): whatever is remembered between requests has to travel as a
  value.
- `main` returns `Unit` and the program runs to its end (4.10). Fatal errors cannot be caught
  and come with a stack trace (7.3, 0030).
- The interpreter runs one thing at a time, and its values are shared with `Rc`, which cannot
  cross threads (0014).
- The client types exist: `HttpMethod`, `HttpRequest` and `HttpResponse` (0031), with `pub`
  constructors, so a test can build one by hand.

## Decision

### 1. A capability of its own: `HttpServer`

`HttpServer` is the eighth capability: a prelude type without constructors, like the other seven
(SPEC 4.6). Only the host makes one, and `main` asks for it as a parameter. The order of 4.10
becomes `Console`, `Files`, `Env`, `Clock`, `Random`, `Process`, `Net`, `HttpServer`, each at
most once. The first seven keep their places, so no program changes. It is not data and has no
`toString`.

```
pub fn main(console: Console, process: Process, server: HttpServer) -> Unit
```

**Why not a method of `Net`.** A program with `Net` reaches other machines; a program with
`HttpServer` is reachable. A function given a `Net` to call one API must not be able to open a
port, and one given an `HttpServer` must not be able to call out. `serve` next to `send` would
make the two kinds of program impossible to tell apart by reading a signature, which is what
capabilities are for (0027). A program that does both asks for both.

**The name.** A type name means one type in the whole program (SPEC 4.3), and `Server` is a
common name for a project's own type. For the reason 0031 wrote `HttpRequest` and not `Request`,
the capability is `HttpServer`; its methods live in the stdlib module `httpServer`, a reserved
name, and the parameter of `main` is called `server` by convention.

### 2. One function: `server.serve`

```
server.serve(address: String, state: S, handler: fn(S, HttpRequest) -> Pair(S, HttpResponse))
  -> Result(S, String)
```

`serve` listens on `address` and, for each request, calls `handler` with the current state and
the request. It does not return until the server is stopped (section 8). It returns `Ok(state)`,
the last state, when stopped on purpose, and `Err(message)` when it could not start or cannot go
on. `HttpServer` has this one method, as `Net` has one.

- **The address is `host:port`, and it is required.** The host is `localhost` (`127.0.0.1`, only
  this machine), an IPv4 address (`0.0.0.0` for every interface) or an IPv6 address in brackets;
  the port is from 1 to 65535. Port 0 is an error (the program could not learn the port it got),
  and so is any other host name (there is no name lookup when binding). `serve` checks this before
  asking the host, the same on every host.
- **The program chooses between the machine and the world**, in the one place it writes the port,
  with no default to forget. A flag, an environment variable read by the host or a
  `serveOnAllInterfaces` would make the same program listen to different machines depending on
  how it was started, with nothing in its text to say so. A deployed program reads the address
  from its environment itself (`env.variable`), an ordinary program decision.
- **The state `S`** is any type. A program with nothing to remember passes `Unit` and returns it.
- **The handler** is any function of that type, by name or a lambda that captures capabilities
  (section 6).

### 3. What a handler receives and returns

The types of 0031 are reused unchanged.

**The request.**

- `method`: one of the six constructors. Any other method (`OPTIONS`, `CONNECT`, `TRACE`, an
  unknown name) never reaches the handler: the server answers `501 Not Implemented`.
- `url` is the request target as the client wrote it, path and query with its `?`, like
  `/notes/3?pretty=yes`. It always starts with `/`. It is **not decoded and not normalized**
  (`%20` stays `%20`, `/a/../b` is given as written) and the server does no interpretation the
  program cannot see. A target that is not origin-form, or has a space, a control character or a
  byte outside ASCII, is malformed (section 9).
- `headers`: as 0031 gives them for a response, names in lowercase sorted by name, a header
  received several times once per value. `host` and `content-length` are there as received.
- `body`: text, UTF-8 with U+FFFD for anything else, up to the limit of section 9. No body is
  `""`. Binary uploads wait for the candidate "Binary data".
- There is no client address in the request, and a request received cannot be passed to
  `net.send` as it is (its `url` is `/notes/3`, not `https://...`); a program that forwards one
  builds a new request.

**The response.** The server writes the status line with the standard reason phrase, the
program's headers in its order, its body as UTF-8, and adds only `content-length`, `date` and
`connection: close`. A header the program did not write is not sent (no `content-type`, no
`server`), as in 0031.

A response that cannot be sent is a program error and a **fatal error** (7.3), with a message
that names the reason. The checks are those of 0031 section 4, turned around: the status is from
200 to 599; a `204` or a `304` has no body; header names and values are valid (no line break or
control character but a tab); the handler may not write `Content-Length`, `Transfer-Encoding`,
`Connection` or `Date`, in any capitalization; the body is at most 10 MB.

For a `HEAD` request the handler answers as for a `GET` and the server sends the headers and the
`content-length` without the body. The handler does not have to know.

### 4. State between requests: the handler is a fold

The handler takes the state as it is and returns the next one with the response. `serve` is a
fold over the requests: the result of one call is the first argument of the next, in the order
the requests were handed to the handler. It is alternative E of 0027, chosen for the case 0027
said it fits: simple in-memory state.

- **Nothing is new in the language.** The state is an ordinary value, the pair is the stdlib's
  `Pair`, and a handler that uses no capability is a pure function.
- **It is the only model that is correct without mutation and without a new capability.** The
  other places for state are outside the program (a database, a capability that does not exist)
  or in a cell, which the language does not have.
- **It is cheap.** `List`, `Dict` and `Set` share structure (0014), so the state is never copied
  per request and the old state is still valid.
- **It is testable without a server**: a test calls the handler with a state and a request and
  compares the pair; feeding the state of one call to the next tests a sequence.
- **`serve` returns the last state** when stopped, so `main` can print a summary or save it
  with `files`.

A program with no state passes `Unit` and gives it back (a parameter is never unused, SPEC 1).
That is two extra words per handler, and the price of one function instead of two (`serve` and
`serveWithState` would be two functions for one job, and two signatures for a handler). When there is a database capability, the
handler captures it (section 6), the state is `Unit`, and the fold is the same function.

### 5. One request at a time

The handler runs one request at a time, in the order the requests arrived, on the interpreter's
thread. Reading requests and writing responses is not serialized: connections are handled by
threads of the host, at most 256 at once, so a slow client does not hold up the others; only the
handler is sequential.

- **The state requires it.** Two requests handled at once would start from the same state, and
  there is no rule to merge the two next states.
- **The interpreter is what it is.** Values are shared with `Rc`, which cannot cross threads
  (0014); concurrent handlers would need `Arc` for every value, or one interpreter per thread,
  and capabilities would have to say in what order two handlers may print.
- **It is enough to start.** A handler that computes takes microseconds to milliseconds. A
  `net.send` inside a handler blocks every other request, up to its 30 seconds (0031); a program
  that is slow that way is the evidence that would justify the next step.

What would have to change for several at once: values that cross threads (or one interpreter per
worker over the same `Program`, which holds no `Rc`); a state that is not a fold over all
requests but lives in a shareable capability (`S = Unit`); and a rule for the order of output.
That needs the database capability first; this decision does not make it harder.

### 6. What else a handler may do

A handler is an ordinary function: it may use `Files`, `Net`, `Console` and the rest by taking
them as parameters, and `main` hands them over by capturing them in a lambda:

```
server.serve("localhost:8080", Unit, fn(state, request) { logged(console, state, request) })
```

The signature of `main` says everything the program can do: `main(server: HttpServer)` alone is
a service that can only compute. The convention of 4.10 applies: the code that decides stays a
pure function and the part that prints or calls is a thin function around it.

- **There is no access log.** The server writes nothing on its own, not a line per request and
  not one at start. The only thing the host writes is the trace of a fatal error in a handler
  (section 10).
- A handler may not stop the server: there is no function that stops a program in the middle
  (4.10), and the server stops by signal (section 8).

### 7. Routing is a `match`

The primitive has no router, no route table, no path parameters and no middleware: a handler is
a function, and it decides with a `match` on the method and the path, which the language checks
for completeness. A list pattern is already a path pattern. `serve` is the boundary with the
host, and it does not carry a way to write routes. The program splits the target
itself; this decision adds no helper for it, since the helpers every API repeats (splitting the
path, reading an id) belong to the layer above `serve`, below. Decoding `%XX` and reading queries belong to the candidate
"Building and encoding URLs", which stays open. A layer above `serve` (a stdlib module with
what every API repeats, and possibly routes) is not excluded: it is the subject of a later
decision, which has to keep one handler type and the coverage check of `match`, or say what it
gives up.

### 8. Lifecycle: `serve` returns when it is stopped

`main` calls `server.serve` and continues when it returns. That fits 4.10 unchanged: the program
still runs to its end, and `serve` is the call that takes a long time.

- **Starting.** If the server cannot start, `serve` returns `Err` at once, without calling the
  handler, and the program decides what it means. The messages are like `cannot listen on
  localhost:8080: the address is already in use`, `... permission denied`, `... the host must be
  localhost or an IP address`, `... the port must be between 1 and 65535`, or the operating
  system's text. A port in use is not a fatal error: a second copy of a program is normal.
- **Stopping.** By the signals that ask a program to stop: `SIGINT`, `SIGTERM` and `SIGHUP` on
  Unix, Ctrl-C and Ctrl-Break on Windows, handled only while `serve` runs. On the first signal
  the server stops accepting connections at once, lets the request being handled finish (the
  write has up to 10 seconds), answers `503 Service Unavailable` to requests already read and
  waiting, and returns `Ok(state)`. The handler is never interrupted. A second signal ends the
  program at once with 128 plus the signal number (130 for Ctrl-C), as `process.run` reports it
  (0030).
- **The exit code** is the rule of 4.10: after `serve` returns, the rest of `main` runs, and the
  program exits with the last code set with `process.setExitCode`, or 0. Stopping with Ctrl-C is
  how a server is meant to end, so it is a 0, not a 130. The one exception is a fatal error in
  some handler (section 10): the program exits with 2.
- **`Err` after it started.** If the listening socket fails for a reason the server cannot
  recover from, `serve` stops and returns `Err("the server stopped: <reason>")`, without the
  state.
- **No keep-alive.** Every response carries `connection: close`. Stopping stays simple, the
  number of threads is bounded, and it is valid HTTP/1.1.

### 9. Limits and safety defaults, fixed and not configurable

A server is read by strangers, so its limits are not the program's to forget or raise, for the
reason 0031 gave for its timeout. Each is a fixed number in the host that a later decision can
change with evidence.

| Limit | Value | When exceeded |
|---|---|---|
| Request line and headers together | 16 KB, at most 100 header fields | `431`, connection closed |
| Request body | 1 MB | `413`, before the body is read when `content-length` says so |
| Time to read a whole request | 10 seconds | `408`, connection closed |
| Time to write a response | 30 seconds | connection dropped |
| Response body (by the handler) | 10 MB | a fatal error of the handler (section 3) |
| Connections open at once | 256 | the next one gets `503` and is closed |

`Expect: 100-continue` gets `100 Continue` only if the declared size fits; any other `Expect` is
a `417`.

**Malformed requests never reach the handler.** The server answers them with a `400 Bad Request`
and a fixed short body and closes the connection; the program is not called and writes no log
line (a log a stranger can fill is a denial of service). These are malformed: a bad request
line, a target that is not origin-form, a header without a colon or with an invalid name or
value, a `content-length` that is not a number or differs between two headers, and HTTP/1.1
without `host`. A version other than 1.0 or 1.1 is `505`; a `transfer-encoding` (a chunked
upload) or an unknown method is `501`.

There is **no TLS**: the port speaks plain HTTP. A program that needs `https` runs behind a
proxy that terminates it.

### 10. A fatal error in a handler: a `500`, and the server goes on

A handler meets requests nobody wrote, and a fatal error in it (a division by zero on a value of
the request, a response that cannot be sent) is a bug that one request can trigger. The program
still cannot catch it, but the host that runs the handler can isolate it:

- the handler call is abandoned and the server answers `500 Internal Server Error` with
  `content-type: text/plain; charset=utf-8` and the body `internal server error`. Nothing of the
  error reaches the client;
- the stack trace goes to stderr, with the usual first line and calls (0030) and a line that
  says which request it was (`while answering GET /notes/3`). It is the only thing the host
  prints on its own;
- **the state is the one before the request**, since the handler never returned a new one, and
  the server goes on;
- when the server stops, the program exits with **2**, as a fatal error does (7.3), even if
  `serve` returned `Ok`: the bug is not hidden by a clean shutdown.

**Why not stop the program.** One request with a bad value would end the service for everyone,
a denial of service by one `curl`, and it would lose the state in memory. Surviving one bad
request is the behavior of every other web stack, and the language keeps its rule that fatal
errors cannot be caught: the program gets no value and no branch, only a `500` for that client
and a trace for the developer. An **internal error** (a bug of inflexible itself, exit code 101,
12.1) still stops the program.

### 11. Testing, the playground and the tests' host

A handler is an ordinary function, so it is tested as one: a test builds an `HttpRequest` by
hand, calls the handler with a state and compares the pair or the `HttpResponse` with
`test::equal`; the state of one call goes into the next for a sequence. A handler that uses a
capability is tested with the fakes of 0032. This decision adds nothing to the `test` module:
what would need a fake `HttpServer` is the wiring in `main`, which has no logic, and a later
decision can add one with evidence.

Not testable in the language's tests, and tested by the host with real sockets on 127.0.0.1 and
a port chosen by the test (the rule against port 0 applies to programs only): the listening, the
HTTP parsing, the limits, the timeouts, the signals and the `500`. A fatal error in a handler
called from a test is a fatal error of the test, with its trace.

Where no port can be opened, `serve` returns an `Err` after the checks of section 2, the same on
every run, in the style of 0031:

- **Tests** (`inflexible test`, the exercise checker, the in-memory host that runs an example's
  `main`): `cannot listen on localhost:8080: tests cannot open ports`.
- **Playground**: `cannot listen on localhost:8080: the playground cannot open ports`. The
  server is not compiled into the WebAssembly module at all; its host answers `this build of
  inflexible cannot open ports`. A `main` asks for an `HttpServer` there like anywhere.

### 12. An example

The smallest program that serves: it answers every request with the path it was asked for.

```
// answer.ifx
pub fn handle(state: Unit, request: HttpRequest) -> Pair(Unit, HttpResponse) {
  let response = httpResponse::HttpResponse(
    status: 200,
    headers: [entry::Entry(key: "content-type", value: "text/plain; charset=utf-8")],
    body: "you asked for {request.url}",
  )
  pair::Pair(first: state, second: response)
}
```

```
// main.ifx
import answer

pub fn main(console: Console, process: Process, server: HttpServer) -> Unit {
  match server.serve("localhost:8080", Unit, answer::handle) {
    Ok(_) -> console.print("stopped")
    Err(problem) -> fail(console, process, problem)
  }
}

fn fail(console: Console, process: Process, problem: String) -> Unit {
  console.printError(problem)
  process.setExitCode(1)
}
```

`curl -i localhost:8080/hello` gets `HTTP/1.1 200 OK`, the `content-type`, `content-length`,
`date` and `connection: close` headers, and the body `you asked for /hello`. Ctrl-C ends the
program, `main` prints `stopped`, and the exit code is 0. Not run: `serve` does not exist yet.

### 13. Out of scope

Each is a separate decision when a program needs it:

- content negotiation, cookies and sessions (cookies are headers, which a handler can write and
  read);
- TLS, HTTP/2 and HTTP/3 (the handler sees a request and a response either way, and `hyper`
  and `rustls` can be added without changing `serve`);
- WebSockets and server-sent events (a connection that outlives a request has no place in a
  function from a request to a response);
- streaming bodies, multipart and form bodies (bodies are one `String` in memory; multipart
  needs bytes);
- static file serving (it needs binary bodies, and is where servers have their bugs);
- CORS helpers (a header written by the handler; `OPTIONS` is refused with `501`, since a
  seventh `HttpMethod` constructor would break every exhaustive `match`, 0031);
- routers, path parameters, middleware and the layer above `serve` (section 7 and the
  alternatives);
- compression, keep-alive, timeouts per request, the client's address, request counters.

### 14. Implementation

**`hyper`, HTTP/1 only, on a runtime of its own in a thread of the host, with `ctrlc` for the
signals.** The interpreter is synchronous and stays so: the server thread runs `hyper` on a small
`tokio` runtime, and the only thing that reaches the interpreter's thread is an owned request
through a channel, as in 0031's choice of a synchronous client for the interpreter's side.

- **Why a library and not our own loop.** Parsing requests from strangers, the limits, the
  timeouts, `Expect: 100-continue`, HTTP/1.0 and 1.1 and shutdown are where servers have their
  bugs, and a hand-written parser is a security-relevant surface that the project would maintain
  alone. `hyper` is the library the Rust servers are built on. It also keeps the door open for
  what section 13 leaves out (TLS with `rustls`, HTTP/2, WebSockets, streaming bodies) without
  replacing the transport later. The handler is still a synchronous function of values; nothing
  async is visible to a program (no second kind of function, 0005).
- **What we still write.** The checks that are ours: the address (section 2), the response
  (section 3), the limit of 256 connections, the `501` for a method that is not one of the six
  (`hyper` accepts extension methods), the fixed answers of section 9 where `hyper` would answer
  differently, and the recovery from a fatal error (below). The limits of section 9 are set
  through `hyper`'s settings (header size and read timeout) or by our own checks, and the
  real-socket tests assert the status of each, so a default of the library cannot change one
  silently.
- **Features.** Only the server and HTTP/1 parts of `hyper`, with `hyper-util` for the runtime
  glue; no TLS, no HTTP/2, no client. The number of crates this adds to `Cargo.lock` and the size
  of the CLI are not measured (nothing is built yet) and are recorded in a note on this
  decision when measured, as 0031 did. `ureq` stays the client: the client never needed an
  executor, and the server's runtime lives only inside the server thread.
- **Rejected**: `tiny_http` 0.12.2, which, read for this decision, does not give section 9 (header
  lines read a byte at a time with no limit on their length or number, no read timeout on a plain
  socket, and a body read lazily by whoever holds the request, here the interpreter's thread),
  and has no TLS or HTTP/2 to grow into; our own loop on `std::net` and `httparse` (the parser
  is already in the lock file through `ureq-proto`), which is the smallest in dependencies and the
  largest in code we would own, and every item of section 13 would be new code of the same kind;
  `rouille`, `axum` and `actix-web` (routers, which section 7 leaves to a later decision, on top
  of `hyper` anyway).

**Threads.** The runtime's threads accept and read connections and write responses; a request is
handed to the interpreter's thread through a channel and its response comes back through
another. Only owned bytes and strings cross threads, never a program value, so `Rc` is not a
problem (0014). The handler runs one request at a time (section 5).

**Signals.** `ctrlc` 3.5 with its `termination` feature (`SIGTERM` and `SIGHUP` with `SIGINT`;
Windows included). The handler only sets a flag that starts `hyper`'s graceful shutdown, and is
installed when `serve` starts.

**Where it lives.** The `Host` trait (0014) gains `listen(address) -> Result<Listener, String>`,
with `next() -> Event` (a request with an id, or `Stopped`) and `respond(id, response)`. The
native `serve` owns the loop: it takes an event, builds the `HttpRequest`, calls the handler
through `Context::call` (a nested machine loop, 0019), checks the response and gives it to the
host. The host never calls the interpreter. Recovering from a fatal error of a handler means the
native receives it as a value from the nested loop, unwinds the value stack to where the call
began and goes on; it is the delicate part and has its own tests.

**WebAssembly: nothing of the server is compiled in.** `hyper`, `tokio`, `ctrlc` and the
listener are dependencies of `inflexible-eval` only for targets that are not WebAssembly
(`[target.'cfg(not(target_family = "wasm"))'.dependencies]`, where `ureq` and `jiff` already
are), so the playground's module has none of their code or size. What it does keep is the
language side: the type `HttpServer` and the module `httpServer` (so a program that asks for a
server type-checks), the address and response checks, and a `serve` that returns the `Err` of
section 11. That is a few declarations and one function, as 0031 measured for the client (9 KB).
The native speed of the handler belongs to the candidate "Rust code generation", which would
reuse this signature unchanged.

### 15. What happens to the candidates

- **"An HTTP server"** is answered by this decision. When implemented, the entry leaves
  `CANDIDATES.md`.
- **"Building and encoding URLs"** and **"Binary data"** stay open: a server gives the target as
  typed and the body as text, and a program that needs to decode or receive bytes is what would
  decide them.
- **"Rust code generation"** stays open.

## Alternatives considered

- **Listening as a method of `Net`.** One less type. Rejected: two permissions with different
  risks in one value (section 1).
- **A router in `serve` itself** (a function per method, a handler per route, a record of
  handlers: `router.get("/notes/:id", show)`, `serve(address, [route(...)])`). Rejected for the
  primitive: it would make `serve` carry a second way to route next to `match`, with patterns the
  compiler cannot check for coverage, and a route table is a value built by calls or a builder
  (the reasons 0031 rejected builders). Middleware is a function that wraps a handler, which the
  language already has. This does not forbid a stdlib layer above `serve`; that is a later
  decision (section 7), and it must be the one way to write an API, not a second one.
- **State in a global or a mutable cell** (`Ref(T)`). The shortest handler. Rejected: the
  language has no mutation (0002), and a cell shared between handlers lets every function depend
  on what another did, the opposite of 0027. A `Store` capability is the honest version of it,
  and waits for the database capability.
- **State kept outside the program as the only option.** The right model for real data, and a
  capability that does not exist; a first version that cannot keep a counter would be unusable
  for small programs. The fold coexists with the later capability (`S = Unit`).
- **No state** (`fn(HttpRequest) -> HttpResponse`). A later `serve` with state would be a second
  function or a change that breaks every handler; with `Unit` the state costs two words.
- **A handler that returns `Result(Pair(S, HttpResponse), String)`.** What does the server answer
  to an `Err`? A `500` with the message shows internals, and a fixed `500` is a second way to
  write the `match` the program already writes. The handler maps its errors to responses itself.
- **An explicit loop** (`server.next()` returns a request and a reply handle, and the program
  recurses). It needs a value with identity (a reply handle used once) and a request that is not
  data, and tests would need a fake server for anything at all.
- **Async handlers.** The language has no second kind of function (0005, 0027 alternative B),
  and the interpreter runs one thing at a time.
- **A separate process** (CGI, FastCGI or a proxy starting the program per request). Each
  request pays for loading the program, and state cannot be kept. A proxy in front is still the
  way to have TLS.
- **Concurrent handlers now** (section 5), **a default bind address** or **a flag or an
  environment variable for it** (section 2), **keep-alive** (section 8), **stopping the program
  on a fatal error in a handler** (section 10), **`tiny_http`** (section 14), and **a page,
  a 404 or an error chosen by the server** (every answer is the handler's, except the fixed short
  ones for requests that never reach it).

## Consequences

- **A program can be a service**, with no new concept beyond the `HttpServer` capability in
  `main` and a `Pair` in the handler's signature.
- **The server is sequential**, so a slow handler delays every other request, and a handler that
  calls another API inherits its latency. The evidence to revisit section 5 is a real program
  where this matters.
- **The HTTP parsing is `hyper`'s**, not ours; what is ours is the set of limits and answers of
  section 9, and the real-socket tests assert each. The price is more dependencies and a larger
  CLI than a hand-written loop (not measured yet), and a runtime inside the server thread.
- **Every server has the same limits and the same shutdown**, none of them in the program. A
  wrong limit is a later decision that changes a number.
- **Two guarantees a program relies on**: a request that does not parse never reaches the
  handler, and a fatal error in a handler costs one `500` and leaves the state as it was.
- **`HttpMethod` has six cases for a server too**, so a request with `OPTIONS` is never seen.

## What changes

- **SPEC**: 3.1 and 4.6 (`HttpServer` and the count of capabilities); 4.10 (the order ends with
  `Net`, `HttpServer`; the hosts; `serve` returns when stopped; the exit code); 7.3 (the response
  that cannot be sent; a fatal error in a handler and the exit code 2); 9 (a router, middleware,
  `http.listen` and a global state become `server.serve`); 12.1 (a note); 13.2 (the module
  `httpServer`, with the signature, the address, the fold, the limits and the messages;
  `HttpServer` among the capabilities that are not data; incoming requests: `url` is the target,
  not decoded). README, ROADMAP and CANDIDATES (drop "An HTTP server"). Notes on 0027 and 0031.
- **Stdlib and type checker**: the type `HttpServer` and the module `httpServer` with `serve`,
  generic in the state; `CAPABILITIES` and `CAPABILITY_ORDER` end with `HttpServer`; the
  messages that list the order gain it.
- **Host and interpreter**: `http/server.rs` (outside WebAssembly) with the `hyper` service, the
  channel to the interpreter's thread, limits, fixed answers and signals; the native `serve` with the address checks, the loop, the
  conversion of requests and responses, the response checks and the recovery from a fatal error;
  `Host` gains `listen`; the other hosts answer `Err` (section 11).
- **Playground**: completions (`httpServer`, `HttpServer`, `serve`) and the cheat sheet.
- **Dependencies**: `hyper` (server and HTTP/1 only), `hyper-util`, `tokio` (a small runtime)
  and `ctrlc` (feature `termination`), all for targets that are not WebAssembly only.
- **Tests**: the address and response checks, the messages and the limits; real-socket tests (a
  `GET` and a `POST`, `HEAD`, each limit and its status, a malformed request that never reaches
  the handler, a slow client that does not block another, an unknown method, a
  `transfer-encoding`, the port in use, 256 connections); a shutdown test with a signal (the
  request in flight finishes, waiting ones get `503`, `Ok(state)`, exit 0, a second signal
  exits 130); a fatal error in a handler (a `500`, the trace, the next request served with the
  state before, exit 2); type fixtures for the order and for `HttpServer` not being data.

## Open questions

- **Several handlers at once** (section 5): whether a handler whose state is `Unit` should run in
  parallel without changing its signature is the most likely first step, and is not decided.
- **Reading a header without building a `Dict` by hand**: `dict::fromList(request.headers)` works
  until a program shows it is noisy.
- **Percent-decoding and queries**: "Building and encoding URLs".
- **The API on top**: routing conventions, JSON bodies and validation are a later decision.
