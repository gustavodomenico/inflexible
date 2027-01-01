# 0031. Network capability and HTTP client

- Status: accepted; replaced in part by [0032](0032-capability-mocks-in-tests.md) (a test no
  longer gets a `Net` that refuses: it builds one with `test::net`)
- Date: 2027-01-01
- Extends: [0027](0027-effects-and-resources.md) and [0030](0030-command-line-essentials.md) (a
  seventh capability, `Net`, at the end of the order)

## Context

After 0030 a program can print, read files, the environment, the clock and random numbers, set
its exit code and run other programs. It cannot talk to another machine. The smallest useful
programs that need to are clients: read a value from a public API, post a result to a service,
check that a site answers. 0027 named the network among the effects and sketched
`system.net()` and `postgres::connect(net, url)`, and its "What changes" left `Net` for a
decision of its own. This is that decision, for the client side only.

An HTTP client is where most libraries offer many ways to do one thing: `get`, `post`, `put`,
`delete`, `getJson`, `postForm`; a status that is an exception in one call and a value in
another; redirects that are followed or not depending on a flag; a timeout that is a parameter,
a field, a builder method or a global setting. The language allows one way to do each thing
(section 1 of the SPEC), reaches the world only through capabilities (0027) and already has the
closest model: `process.run` (0030) takes one description of what to do, returns `Ok` with what
happened, whatever it was, and `Err` only when nothing happened.

An HTTP **server** is not part of this decision. A server waits for requests and answers each
one by calling the program back; whether requests are handled one at a time or at once, how the
handler reaches shared state, and how a program that never returns from `main` stops are
questions about concurrency, which the language has not decided. It stays a candidate (below).

## Decision

### 1. `Net`, the seventh capability

`Net` is a prelude type without constructors, like the other six (SPEC 4.6): only the host makes
one, and `main` and tests ask for it as a parameter. The order becomes `Console`, `Files`, `Env`,
`Clock`, `Random`, `Process`, `Net`. The six keep their places, so no program changes; `Net` goes
last, after `Process`, because both act beyond the program, and the network reaches beyond the
machine. The order is read from `CAPABILITY_ORDER` in `stdlib.rs`, so this was one line there
and the checker's list of capability types. Like the others, `Net` is not data and has no
`toString`.

A library that needs the network (a database driver, in the sketch of 0027) will take a `Net`
and return a value of its own type. There is no such library yet; `Net` has one method.

### 2. One function for every request

```
net.send(request: HttpRequest) -> Result(HttpResponse, String)
```

There is no `get`, `post` or `getJson`: each would be `send` with one field fixed, a simple
combination of another function (SPEC 13.1, rule 7). A request is a value, built with a `pub`
constructor, so it can be built in a pure function, tested, logged and sent later.

The types, each in its own stdlib module (SPEC 4.1):

```
// httpMethod
type HttpMethod {
  pub Get
  pub Post
  pub Put
  pub Patch
  pub Delete
  pub Head
}

// httpRequest
type HttpRequest {
  pub HttpRequest(method: HttpMethod, url: String, headers: List(Entry(String, String)), body: String)
}

// httpResponse
type HttpResponse {
  pub HttpResponse(status: Int, headers: List(Entry(String, String)), body: String)
}
```

```
let request = httpRequest::HttpRequest(
  method: httpMethod::Post,
  url: "https://api.example.com/notes",
  headers: [entry::Entry(key: "Content-Type", value: "application/json")],
  body: json::serialize(note),
)
match net.send(request) {
  Ok(response) -> console.print("{response.status}: {response.body}")
  Err(problem) -> console.printError(problem)
}
```

- **The `Http` prefix.** A type name means one type in the whole program (SPEC 4.3), so a stdlib
  type takes its name from every project. `Request` and `Response` are common names for a
  project's own types (a loan request, a survey response), and a module `method` would take a
  word the language already uses for something else (a method call, 0015). `HttpRequest` says
  which protocol it is, leaves the short names to projects, and written as a word it follows
  0009 (`Http`, not `HTTP`). A future server can use the same three types.
- **Headers are `List(Entry(String, String))`**, not a new `Header` type. `Entry` is the stdlib's
  key and value record; a `Json` object already keeps its fields as a `List(Entry(String, Json))`
  for the same reasons: HTTP headers keep their order and may repeat (`set-cookie`), which a
  `Dict` cannot hold, and `dict::fromList(response.headers)` turns them into one when the program
  wants to look them up. A `Header(name, value)` record would be a second key and value type
  that differs only in its field names.
- **`pub` constructors.** Every method, URL, list of headers and body makes a value: a request is
  checked when it is sent (section 4), not when it is built, and a response is whatever the
  server said. A test builds an `HttpResponse` by hand to check the code that reads one, as it
  builds a `ProcessOutput`.
- **Data.** The three types are made of data types, so they can be serialized and decoded like
  `ProcessOutput` (a request can be logged as JSON, a response saved as a fixture). `Net` is not.
- **Six methods.** `OPTIONS`, `CONNECT` and `TRACE` are left out: browsers send the first for
  CORS, proxies use the second and servers disable the third; programs do not send them.
  Adding a constructor later breaks every exhaustive `match` on `HttpMethod`, so the list is
  the common six rather than every method registered.
- **JSON** goes through `json::serialize` for the body and `json::parse` and `fromJson` for the
  answer. There is no JSON request function and no `Content-Type` added for it: the program
  writes the header.

### 3. `Err` only when no response came

- `Ok(response)` for **any status**: a 404 or a 500 is an answer from the server, and whether it
  is a failure is for the program to decide, as for the exit code of `process.run`. A program
  that wants only a 200 says so with a `match` on `response.status`.
- `Err(message)` when there is no complete response: the request cannot be sent (section 4), the
  host is not found, the connection is refused or drops, TLS fails, the time runs out (section
  6), or the body is larger than the limit (section 7). The message names the request:
  `cannot send GET https://example.com/items: connection refused`.
- **Redirects are not followed.** A 301, 302, 307 or 308 is an `Ok` with its `location` header,
  like every other status. Following them would send a second request the program did not
  write, with rules it cannot see (which method and body go to the new URL, whether an
  `Authorization` header goes to another host) and a limit to choose; not following them keeps
  one request per `send`, and a program that wants to follow reads `location` and sends again.
  The browsers' `fetch` and most clients follow by default; here the response is what the
  server said, as `process.run` returns what the program did.

### 4. Checks before a request leaves

Some mistakes can be found without the network, and `net.send` finds them the same way on every
host, tests and the playground included, before the host is asked. Each is an `Err` with the
message `cannot send <METHOD> <url>: <reason>`:

- the URL must start with `http://` or `https://` (in lowercase, the one spelling), and have a
  host: `the URL must start with http:// or https://`, `the URL has no host`;
- the URL is text that is already encoded: a space or a character outside ASCII is an error
  (`the URL contains a space, which must be written %20`, ``the URL contains `é`, which must be
  percent-encoded``, `the URL contains a control character`). There is no helper to encode a URL
  yet (candidate below); an address that cannot be parsed after these checks is `invalid URL:`
  and the parser's reason;
- a `Get` or a `Head` has no body: `a GET request has no body`, as in `fetch`. A `Delete` may
  have one;
- a header name is letters, digits and ``!#$%&'*+-.^_`|~`` (RFC 9110): ``invalid header name `X
  Y` ``; a value has no line break or control character other than a tab, which would start a
  header of its own: ``the value of the header `X` contains a line break or a control
  character``;
- `Host`, `Content-Length`, `Transfer-Encoding` and `Connection` are written by the client from
  the URL, the body and the connection, so a program may not write them, in any capitalization:
  ``` `Content-Length` is a header that inflexible writes itself```. A program that wrote them
  could only contradict what is sent.

### 5. What is sent and what comes back

- **Sent**: the method, the URL, the program's headers in its order, and its body as UTF-8. The
  client adds only what HTTP needs: `Host`, `Content-Length` (for every method that takes a
  body, `0` for an empty one, which servers expect of a `POST`), and `User-Agent:
  inflexible/<version>` unless the program wrote its own (some APIs refuse requests without
  one). No `Accept`, no compression, no cookies: a header the program did not write is not
  sent.
- **Received**: `status` is the number; `headers` have lowercase names (HTTP/2 writes them so,
  and HTTP/1.1 names are case-insensitive, so one spelling makes them comparable with `==`),
  sorted by name, with a header received several times appearing once per value, in the order
  received; `body` is text.
- **Text only.** The body is read as UTF-8, and bytes that are not UTF-8 become U+FFFD, like
  `console.readLine` and `process.run`. A `charset` in `Content-Type` is not read: one encoding,
  the one the language's strings have. Binary bodies (an image, a zip) need a bytes type the
  language does not have; until then they cannot be downloaded intact. A `Head` has an empty
  body.
- **Proxies** come from the environment, as for `curl` and `git`: `HTTPS_PROXY`, `HTTP_PROXY`,
  `ALL_PROXY` and `NO_PROXY`. They belong to the machine, not to the program.

### 6. A fixed timeout

A request has **30 seconds**, from the start of the connection to the last byte of the body;
then it is `Err("cannot send GET <url>: no response within 30 seconds")`. The timeout is not a
field of `HttpRequest`: every request would have to write it, since constructors have no
optional fields, and a timeout is rarely a property of one request in a small program. Without
any timeout a server that never answers would hang the program forever, which is worse than a
limit that a slow server sometimes reaches. If programs need another limit, a later decision can
add it with evidence of which one.

### 7. Limits

- A response body may have up to **10 MB** (10,000,000 bytes); a larger one is
  `the response is larger than 10 MB`. The interpreter holds the body as one `String`, so the
  limit keeps a wrong URL (a video, an endless stream) from filling the memory.
- The headers of a response may take up to 64 KB, the client's default.
- A request has no limit of its own: its body is already a `String` in memory.

### 8. HTTPS

- **Certificates are always verified**, and there is no way to turn it off: a flag to accept any
  certificate would be a second kind of HTTPS, and the insecure one. `http://` stays available
  for local servers and the few sites without TLS.
- **The trust store is the operating system's**: the system's verifier on macOS and Windows, the
  system's certificate files on Linux. While this was built, requests with Mozilla's list of
  authorities (bundled in the binary) failed on a machine whose network inspects TLS with an
  authority of its own, which the system trusts and `curl` uses; a program should trust what the
  machine trusts, the same as the other tools on it. A certificate that is not trusted is
  `the server's certificate is not valid:` with the reason (`it has expired`, `it is for another
  host name`, `it is not signed by an authority this machine trusts`, or the system's own text).
  A Linux system without certificate files (a minimal container) has to install them, as for
  `curl`.

### 9. Hosts

- **CLI**: the real network, through the client below. The output printed so far is flushed
  before a request, so it shows while the program waits.
- **Tests** (`inflexible test`, the exercise checker and the in-memory host of the examples):
  `net.send` returns `Err("cannot send GET https://example.com/: tests cannot use the network")`,
  after the checks of section 4. A test's result must not depend on the network. A test checks
  the code that reads a response with an `HttpResponse` built by hand; fakes for capabilities
  wait for the candidate "Mocks for capabilities".
- **Playground**: `Err("cannot send GET https://example.com/: the playground cannot use the
  network")`. A synchronous `XMLHttpRequest` from the run worker was considered: browsers allow
  it in workers, but a page can only read the answers of servers that allow it (CORS), which
  most APIs do not; the browser follows redirects itself, against section 3; and it refuses to
  let a page write some headers (`User-Agent`, `Connection`). Programs would behave differently
  in the playground and in the CLI, for reasons a reader cannot see in the code. An `Err` is what
  a program already handles, so a program that handles it runs in both.
- **WebAssembly**: the HTTP client is not compiled into the playground's module at all: it is a
  dependency of `inflexible-eval` only for targets that are not WebAssembly, and the
  `SystemHost` of a WebAssembly build (which the playground does not use) answers `Err` with
  `this build of inflexible cannot use the network`.

### 10. The client: `ureq` with rustls and ring

The interpreter is synchronous, so the client is a small blocking one: **`ureq` 3.6.1** (MIT OR
Apache-2.0), with its TLS from **rustls** 0.23 (Apache-2.0 OR ISC OR MIT), **ring** 0.17 for the
cryptography (Apache-2.0 AND ISC) and **rustls-platform-verifier** 0.7 for the trust store (MIT
OR Apache-2.0). It pulls in `http`, `httparse`, `ureq-proto`, `rustls-webpki`, `rustls-pki-types`,
`base64`, `percent-encoding`, `utf8-zero`, `untrusted`, `subtle`, `zeroize` and `getrandom`, all
under MIT, Apache-2.0, ISC or BSD-3-Clause; on macOS `security-framework` and `core-foundation`
(bindings to the system's frameworks), on Windows `windows-sys`, on Linux `rustls-native-certs`
and `openssl-probe` (which only looks for the certificate files; nothing links OpenSSL). No
system library has to be installed on any of the five release targets.

- `ureq` is asked for TLS without a provider (`rustls-no-provider`, `platform-verifier`), and
  `rustls` is listed once more in `inflexible-eval` only to give it ring. ureq's default
  provider, aws-lc-rs, needs NASM to build for Windows on x86_64 unless a feature of its
  `-sys` crate is enabled, and the release runners do not have it; ring builds with the C
  compiler alone on all five targets, and ships prebuilt objects for Windows. rustls marks its
  ring provider deprecated because it has no post-quantum key exchange; the classical exchanges
  it offers (X25519, P-256) are what servers accept today. Changing the provider is one function
  in `http/client.rs`.
- **Size**: the release binary of the CLI on macOS arm64 grows from 4.1 MB to 6.4 MB (4,123,232
  to 6,442,096 bytes). With aws-lc-rs it was 8.0 MB. The WebAssembly module has no HTTP
  client (section 9); it grows only by the new declarations and natives, 9 KB (1,767,048 to
  1,775,926 bytes).
- Rejected clients: `reqwest` (built on an async runtime, tokio, and several times larger);
  `curl` bindings (a system library, or a C build of libcurl and a TLS library); `minreq` and
  `attohttpc` (smaller communities, fewer of the settings above); writing HTTP/1.1 over
  `TcpStream` by hand (chunked bodies, keep-alive, proxies and TLS are where the bugs are).

### 11. Errors and stack traces

`net.send` returns its problems as values and never stops the program: there is no new fatal
error. It does not call back into the program, so a fatal error after a request has the same
trace as anywhere else (0030); a test in the CLI checks it. The messages:

- `cannot send <METHOD> <url>: ` followed by one of: `connection refused`, `host not found`,
  `the server closed the connection`, `connection failed`, `no response within 30 seconds`,
  `the response is larger than 10 MB`, `the server's certificate is not valid: <reason>`,
  `TLS error: <reason>`, `invalid URL: <reason>`, `invalid request: <reason>`,
  `the answer is not valid HTTP: <reason>`, `the proxy set in the environment (HTTPS_PROXY,
  HTTP_PROXY or ALL_PROXY) is not a valid URL`, the reasons of section 4, `tests cannot use the
  network`, `the playground cannot use the network`, or the operating system's text for another
  failure of the connection.

## Alternatives considered

- **`net.get(url)`, `net.post(url, body)` and the rest.** The usual design; each is `send` with
  the method fixed (13.1, rule 7), and every other field would need its own variant.
- **A builder** (`request::get(url).header(...).body(...)`). A second way to write a value that a
  constructor already writes, with named fields.
- **`Err` for a status of 400 or more.** Then a program could not read the body of a 404 or of a
  validation error, and the line between success and failure would be the library's, not the
  program's (the same reason `process.run` returns `Ok` for a non-zero exit code).
- **Following redirects**, by default or with a flag. Hidden requests, or a setting; see
  section 3.
- **A timeout field, or `sendWithTimeout`.** Every request would name it, or there would be two
  functions; see section 6.
- **Headers as `Dict(String, String)`.** Loses repeated headers and their order.
- **A `Header` record.** A second key and value type; see section 2.
- **`Request` and `Response` as names.** They would take two common names from every project;
  see section 2.
- **Accepting `HTTP://`**, or adding `https://` to an address without a scheme. More than one
  spelling of the same URL, or a guess.
- **Mozilla's root certificates in the binary** (`webpki-roots`). The same trust on every machine,
  but not the machine's: it failed behind a network that inspects TLS, where `curl` works.
- **A flag to skip certificate verification.** See section 8.
- **Real requests in the playground** through `XMLHttpRequest` or `fetch`. See section 9.
- **A fake network in tests** that answers from a table. It is the candidate "Mocks for
  capabilities", which needs a rule for who may build a capability; until then a test builds an
  `HttpResponse`.
- **An async client** (`reqwest`, `hyper`). The interpreter runs one thing at a time; an async
  runtime would only be started to wait for one request.
- **aws-lc-rs for the cryptography** (ureq's default). Post-quantum key exchange, but a larger
  binary (8.0 MB) and NASM to build for Windows; see section 10.

## What changes

- **Stdlib declarations** (`stdlib.rs`): the modules `httpMethod`, `httpRequest`,
  `httpResponse` (with `pub` constructors) and `net` (`send`); `CAPABILITIES` and
  `CAPABILITY_ORDER` end with `Net`.
- **Type checker**: `Net` is a built-in type without constructors, in the capability list.
- **Interpreter** (`inflexible-eval`): `http.rs` with the request and response, the checks of
  section 4 and the messages; `http/client.rs` (only outside WebAssembly) with the `ureq` client;
  the natives of `net`, `httpMethod`, `httpRequest` and `httpResponse`; the `Host` trait gains
  `send_http`; `SystemHost` keeps one client for the run, so requests to the same server reuse
  the connection; `BufferedHost` refuses with the tests' message.
- **CLI**: the test host refuses with the tests' message.
- **WebAssembly and playground**: the playground's host refuses with its message; completions
  (`net`, the three modules, `Net`) and the cheat sheet. `package-lock.json` does not change.
- **Dependencies**: `ureq` and `rustls` in `inflexible-eval`, for targets that are not
  WebAssembly; `Cargo.lock` gains their packages.
- **Examples**: a new category, *The network*, with *HTTP requests*: a `GET` to a public test
  API (`jsonplaceholder.typicode.com`) whose JSON answer is read into a project type with
  `fromJson`, a `match` on the status, the `Err` of a request that got no answer, and tests that
  check the reading with an `HttpResponse` built by hand. Its expected output is the tests'
  `Err`; its description says what it prints with the CLI.
- **SPEC**: 3.1, 4.6, 4.10 (the table, the order, the hosts), 9, 12.2, 13.2 (`net`,
  `httpMethod`, `httpRequest`, `httpResponse`, the playground paragraph and the data types). The
  README, ROADMAP (M6i), CANDIDATES (an HTTP server; URL building and encoding; binary data) and
  the notes on 0027 and 0030.
- **Tests**: unit tests of the checks, of reading and building the values, of the error
  messages (TLS, DNS, timeouts, refused connections) and of the client against servers on
  127.0.0.1 (headers sent and received, every status an answer, no redirects, `HEAD`, bodies
  that are not UTF-8, the size limit, a server that does not answer); type fixtures for the
  order with `Net`, `Net` not being data, and tests asking for `Net`; CLI end-to-end tests with a
  server on an ephemeral port of 127.0.0.1 (a `GET` with headers, a `POST` with a JSON body
  decoded back, a 404 as `Ok`, a refused connection, requests that cannot be sent, a fatal error
  after a request with its trace) and a test asking for `Net`; WebAssembly tests for the
  playground's `Err` and the exercise checker's.
