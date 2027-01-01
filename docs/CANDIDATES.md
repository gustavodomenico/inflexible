# Candidates

Ideas for the language that are **not decided**. They are here to be debated, not scheduled.

| Document | Holds |
|---|---|
| [decisions/](decisions/) | what was decided, and why |
| [ROADMAP.md](ROADMAP.md) | what will be built, and in which order |
| this file | what is still open |

An entry has a **problem** (the real pain, with code if possible), a **proposal**, its **costs**
(which rule of the language it fights, usually "one way only"), and **what would decide it**
(the evidence that would make us accept or drop it). Its state is:

- `open`: under debate;
- `accepted`: becomes a decision in [decisions/](decisions/) and leaves this file, leaving a link;
- `rejected`: stays here with the reason, so the same discussion does not start again.

## Open

### Precedence of `not`

- **Problem:** the approved table puts `not` above comparisons, so `not x == y` means
  `(not x) == y`, which is a type error for most `x`. In Python it means `not (x == y)`.
- **Proposal:** put `not` below comparisons.
- **Costs:** `not` then binds looser than `-` and `*`, unlike the unary minus, and the table in
  SPEC 5.5 gets one more exception to explain.
- **What would decide it:** how often the current rule produces a type error in real programs
  (the exercises and examples are the first source). Noted in decision 0011.

### Extension methods

- **Problem:** a method is a function whose first parameter has the module's own type (decision
  0015). A helper over `Int`, `String` or `List` from another module cannot be a method, so a
  chain breaks in the middle and reads inside out again:
  `text.trim().normalize().split(",")` becomes `split(normalize(text.trim()), ",")`.
- **Proposal:** an explicit marker (`fn normalize(self text: String)`), allowed only in modules
  without a type of their own, imported by the programs that use it, and visible only there.
  A clash with the stdlib or with another extension is a compile error, never a silent priority.
- **Costs:** a method call stops being resolved by the receiver's type alone; method calls need
  an `import` again; `.normalize()` no longer says whether it is stdlib or project code; a later
  stdlib function can clash with a project extension.
- **What would decide it:** how often a chain breaks because of a helper in real programs. Until
  then, a `let` names each step.

### Methods as values (bound methods)

- **Problem:** a method is only called as `receiver.method(args)`, and passed as a value it takes
  the module prefix (`xs.map(int::toString)`, decision 0015). A method whose receiver is not the
  element cannot be passed: `xs.each(console.print)` is an error, and the one way is a lambda,
  `xs.each(fn(x) { console.print(x) })`.
- **Proposal:** allow a bound method as a value, so `console.print` means "the function that
  prints on this console".
- **Costs:** a second spelling for the same call (`console.print` and the lambda), against "one
  way only"; `x.name` would be a field or a method, which decision 0015 avoided by forbidding a
  method with the name of a field; the forwarding-lambda rule (0021) would have to flag the
  lambda in the cases the bound method replaces.
- **What would decide it:** how often real programs wrap a capability call in a lambda that only
  forwards its argument.

### `decode` as a method

- **Problem:** `json::decode(j)` and `resource::decode(r)` are called with the module prefix,
  because their receiver is not of the module's type (decision 0024), while the reading methods
  (`j.field("x")`) are methods.
- **Proposal:** call it `j.decode()`.
- **Costs:** the target type is chosen by the result type, not the receiver, and `decode` is
  allowed only inside the target type's module; a method form hides that restriction.
- **What would decide it:** the first programs that decode several types in a row.

### Data constraint through type variables

- **Problem:** `json::serialize` and `decode` accept only concrete data types, so a generic helper
  cannot call them. `comparable` propagates through type variables; the data constraint does not.
- **Proposal:** let the constraint propagate, as `comparable` does.
- **Costs:** another implicit constraint to explain in signatures and error messages.
- **What would decide it:** a real helper that needs it, such as `respond(value: T) -> Response`.

### `.yml` and other resources

- **Problem:** `resource::load` accepts only `.yaml` files.
- **Proposal:** accept `.yml`, or plain text resources (a long message, a template).
- **Costs:** two extensions for one format breaks "one way"; text resources need their own type
  or function.
- **What would decide it:** a program that needs a long text outside YAML (see also
  Translations in [ROADMAP.md](ROADMAP.md)).

### Property-based testing

- **Problem:** tests list cases by hand, so the cases the author did not think of stay untested.
- **Proposal:** generate inputs from types and check a property.
- **Costs:** needs shrinking and a way to write generators; a second style of test next to the
  first. Random data is there since decision 0030: a test that takes a `Random` gets numbers from
  a fixed seed.
- **What would decide it:** how the stdlib and the exercises are tested once they are large.

### Rust code generation

- **Problem:** the interpreter is fast enough today (`fib(30)` in about 0.5 s), but it limits
  programs that need more speed, and a program cannot be shipped without it.
- **Proposal:** `inflexible` emits a Rust project from the IR, and the developer builds it with
  `cargo` if they want a native executable. The interpreter stays the default and the reference,
  and the same tests run against both. The standard library natives become a runtime crate
  shared by the interpreter and the generated code. Deep recursion needs three techniques: a
  self tail call becomes a `loop`, other tail calls use a trampoline, and non-tail recursion runs
  on a thread with a large stack. It replaces the bytecode VM planned before (M7), which, without
  a JIT, would gain little.
- **Costs:** the Rust toolchain is needed, but only by those who choose this path, and every
  build takes seconds to minutes. Errors of the generated code must be reported against the
  `.ifx` source. A second way to run a program has to keep the same behavior as the first.
  Other backends stay possible and are not planned: C, Cranelift, LLVM, WebAssembly, or an
  `inflexible build` that bundles the interpreter with the program.
- **What would decide it:** the first program that needs the speed or a single executable, such
  as a web server. The experiment on recursion is done: tail calls and the interpreter's
  2,000,000 nested calls are reachable, and the open cost is the arbitrary-precision `Int` and
  how values are boxed ([experiments/rust-recursion](experiments/rust-recursion/README.md)).

### Packages and external dependencies

- **Problem:** a project can only use its own modules and the stdlib.
- **Proposal:** a manifest file and a way to depend on other projects. A package is worth having
  when there are external dependencies: it is then a real unit, with a version, a manifest and
  type names that can clash with the project's. It is not worth having to group imports.
- **Costs:** versions, a registry or addresses, and a way to avoid two copies of a type with the
  same name (decision 0015 says a type name means one type in the whole program).
- **Not taken now:** making a folder a package (`import geometry` exposing every module of the
  folder, and the modules of one folder seeing each other without an import). Reading a call
  would no longer tell where it comes from, adding a file could break files that were not
  touched, and an import would no longer tell which modules are used; with no file above 4
  imports and none using subfolders, there is no problem to solve yet (decision 0028).
- **What would decide it:** more than one project wanting to share modules.

### Writing the stdlib in inflexible

- **Problem:** `option`, `result` and parts of `list` are Rust natives, though they are pure
  functions (decision 0014).
- **Proposal:** write them in inflexible, now that the type checker exists.
- **Costs:** the interpreter runs them slower than the natives, and the stdlib would depend on
  its own bugs.
- **What would decide it:** after the Rust code generator, or if natives become hard to keep in sync with
  their declarations.

### Mocks for capabilities

- **Problem:** a test cannot ask for a fake file system, environment, console, clock or network.
  It gets the real ones, except the clock, which is fixed, the console, which has no input and
  captures the output (decisions 0027 and 0029), and `Process` and `Net`, which refuse to run
  programs and send requests (decisions 0030 and 0031). A test of code that calls an API builds
  an `HttpResponse` by hand and tests the function that reads it, but not the call itself.
- **Proposal:** a test-only way to substitute capabilities, to be decided in its own ADR
  together with fake databases; for `Net`, a table of requests and the responses to give.
- **Costs:** capabilities have no public constructor (SPEC 4.6), so fakes need a rule for who may
  build one and how a program under test receives it.
- **What would decide it:** the first test that needs a fake file system or a fake `Postgres`.

### An HTTP server

- **Problem:** decision 0031 gave programs an HTTP client; a program still cannot answer
  requests, so the web service sketched in decision 0027 (`http::serve(net, 8080, handler)`)
  cannot be written.
- **Proposal:** a method of `Net` that listens on a port and calls a function of the program for
  each request, `fn(HttpRequest) -> HttpResponse`, reusing the types of decision 0031 (the URL of
  an incoming request being its path and query).
- **Costs:** it needs a decision on concurrency first: whether requests are answered one at a
  time (simple, and slow behind one slow request) or at once (the interpreter runs one thing at
  a time, and values would have to be shared between threads); how a handler keeps state
  between requests in a language without mutation (decision 0027, alternative E); how a `main`
  that never returns is stopped, and what the exit code is then; and how tests reach it without
  a port. The playground cannot listen at all.
- **What would decide it:** a concurrency decision, and the first program that needs to serve
  (the Rust code generation candidate names a web server as its likely first user).

### Building and encoding URLs

- **Problem:** `net.send` takes the URL as text that is already encoded (decision 0031): a space
  or a character outside ASCII is an `Err`. A query with a value typed by a user
  (`?q=São Paulo`) has to be percent-encoded by hand, and there is no function to do it.
- **Proposal:** a `url` module with `encode(text: String) -> String` for one component, or a
  `Url` type built from parts (scheme, host, path segments, query entries) with a `toString`.
- **Costs:** a second way to write a URL next to the string literal; which characters a
  component keeps depends on where it goes (a path segment, a query value), which is either
  several functions or a type; a type is a larger API to keep.
- **What would decide it:** the first programs that send queries with values they did not
  write.

### Binary data

- **Problem:** a `String` is UTF-8 text, so an HTTP body, a file or the output of a program that
  is not text (an image, a zip) cannot be read intact: bytes that are not UTF-8 become U+FFFD
  (decisions 0030 and 0031).
- **Proposal:** a `Bytes` type with its own module, and functions that read and write it next
  to the text ones (`files.readBytes`, a `body` of either kind).
- **Costs:** a second type for the contents of a file or a body, and a second function for each
  effect that reads them, or a sum type in every result.
- **What would decide it:** the first program that needs to download or copy a file that is not
  text.

### A tutorial

- **Problem:** the SPEC is a reference and the examples are separate topic cards read in any
  order. Nothing teaches the language from start to finish, or explains why each rule exists
  where a newcomer first meets it.
- **Proposal:** a Tutorial tab in the playground, in the same layout as Examples (chapters,
  text, editor), that builds **one program** across its chapters: an `expenses` command line
  tool that grows from printing a total to reading a CSV file, reporting by category, handling
  bad lines with `Result`, testing, exporting JSON and converting currencies with `net.send`
  (decision 0031).
  Each feature enters when the program needs it. Each chapter ends with "what does not exist
  here, and why" (the one-way rule behind it), links to two or three examples instead of
  copying them, and one or two exercises. The code of each chapter is a real project in
  `tutorial/<chapter>/` with its `output.txt`, checked by CI like the examples, and the text
  includes those files instead of repeating the code.
- **Roles, to avoid overlap:** the tutorial teaches in order; examples answer "how do I do X"
  (the `basics` category would shrink, since the tutorial covers it); exercises practise; the
  SPEC states the rules.
- **Costs:** a second body of prose that must follow every language change; a new tab and its
  loader in the playground.
- **What would decide it:** after the syntax settles (decisions 0028 and 0029 change imports,
  interpolation and `main`, which the first chapters teach), and before a push for adoption.

## Rejected

### Constraints on generics (traits, interfaces)

- **Reason:** probably never. Passing a function covers the use case, and a trait system is a
  second way to do the same thing.
