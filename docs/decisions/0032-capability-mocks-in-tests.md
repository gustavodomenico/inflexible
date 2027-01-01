# 0032. Capability fakes in tests

- Status: accepted; corrected: the failure display of section 4 is the real output of
  `inflexible test`, and the range check of `Random` covers the floats of `test::random` too
- Date: 2027-01-01
- Extends: [0027](0027-effects-and-resources.md), [0029](0029-leaner-syntax.md),
  [0030](0030-command-line-essentials.md) and [0031](0031-network-and-http-client.md) (tests build
  fake capabilities with the `test` module)
- Replaces in part: [0029](0029-leaner-syntax.md) and [0031](0031-network-and-http-client.md) (a
  test no longer asks for capabilities as parameters and gets test versions of them)

## Context

A program reaches the world through seven capabilities (0027, 0029, 0030, 0031): `Console`,
`Files`, `Env`, `Clock`, `Random`, `Process` and `Net`. A function that takes one is tested by
asking for the same capability in the test and passing it on (SPEC 12.2). What the test gets is
chosen by the runner, and it is not what the test needs:

- `Net` and `Process` refuse: `net.send` and `process.run` return an `Err` for every call. Code
  that calls an API cannot be tested end to end. A test builds an `HttpResponse` by hand and
  tests the function that reads it, but never the function that sends the request and decides
  what to do with the answer (a 404, a timeout, a body that is not JSON).
- `Clock` is fixed at 2000-01-01T00:00:00Z in UTC, `Random` starts from a fixed seed, `Console`
  has no input, `Env` has no arguments. A test of code that depends on the date cannot choose
  the date, and one that reads a line cannot give it one.
- `Files` and `Env` are the real ones in the CLI and empty in the playground, so the same test
  can pass in one host and fail in the other.

The candidate "Mocks for capabilities" (CANDIDATES.md) named the obstacle: capabilities have no
constructor (SPEC 4.6), so a fake needs a rule for who may build one and how the code under test
receives it. Decision 0031 left it open ("a table of requests and the responses to give").

The one requirement that shapes this decision: **nothing is pre-configured.** The test itself
says what the fake receives and returns. There is no default fixture, no table of canned
responses supplied by the runner and no implicit behavior to discover by running the test. What
the test did not configure does not exist.

The constraints are the language's own. There is one way to do each thing (SPEC 1). Everything
is immutable, so a fake cannot be an object that a test changes. A capability is an ordinary
value passed down as an argument (4.10), and the code under test must not change for a test:
no special mode, no second signature. There are no traits or interfaces, so a fake cannot be
"another implementation" of a capability type. The `test` module exists only inside `tests/`
(12.2). Decision 0029 removed `test::system()` because tests and `main` would reach the world in
two ways, and that reason must still hold.

## Decision

### 1. A test builds each capability it uses, with one function of the `test` module

The fake of a capability is a value of the capability's own type, made by one function of the
`test` module, with the capability's name in camelCase:

| Function | Gives |
|---|---|
| `test::console(input: List(String)) -> Console` | a console whose `readLine` returns the lines of `input`, then `None` |
| `test::files(files: List(Entry(String, String))) -> Files` | files with those paths and contents, and no others |
| `test::env(args: List(String), variables: List(Entry(String, String))) -> Env` | exactly those arguments and variables |
| `test::clock(now: Instant, zone: Zone) -> Clock` | a clock that always says `now` and `zone` |
| `test::random(ints: List(Int), floats: List(Float)) -> Random` | the numbers to hand out, one per call |
| `test::process(runs: List(Entry(List(String), Result(ProcessOutput, String)))) -> Process` | the programs it may run and what each gives |
| `test::net(exchanges: List(Entry(HttpRequest, Result(HttpResponse, String)))) -> Net` | the requests it expects and what each gives |

The result is an ordinary value of type `Console`, `Files`, and so on. The code under test takes
the capability as a parameter, exactly as it does for `main`, and cannot tell a fake from the
real one: no change, no special mode, no second signature. The test passes it down like any
argument, and a lambda captures it like any variable.

**This does not break SPEC 4.6.** A program still cannot build a capability: `Net()` is still an
error, and the fake functions are not constructors of the type, they are stdlib functions, like
`clock.now()` or `json::decode`. They are
native: the test host makes the value, as the CLI's host makes the real one for `main`. What
they are not is available to programs: the `test` module can only be used in `tests/`, so
nothing that runs in `inflexible run` can build a fake, and a fake never reaches a user's
machine or a production run.

**This does not bring back `test::system()`.** Decision 0029 removed it because a test could
get the world in two ways, a parameter and a function. Here there is one: a test never asks for
a capability as a parameter (section 5), it builds every one it uses, so the test is the place
where the world is chosen, as the host is for `main`. Each capability has exactly one builder,
with no optional parameters and no second form: a test that needs an `Env` with no variables
writes `test::env(["--verbose"], [])`. There is no `test::system()` and no function that builds
all seven at once.

### 2. The test configures behavior with values

Everything a fake does comes from the arguments of its function: lists of entries, and nothing
else. There are no functions to pass in, no matchers and no later calls that change a fake. The
pairs are `Entry`, the stdlib's key and value record (0031 uses it for headers), so no type is
added.

- **`Net`**: each entry is a request the test expects, as the key, and what to give back as the
  value, an `Ok(HttpResponse)` or an `Err(String)`. A request is matched by being equal to the
  key: same method, URL, headers in the same order and body. There are no partial matches.

```
// src/weather.ifx
pub fn describe(net: Net, city: String) -> Result(String, String) {
  let request = httpRequest::HttpRequest(
    method: httpMethod::Get,
    url: "https://api.example.com/weather?city={city}",
    headers: [],
    body: "",
  )
  let response = net.send(request)?
  match response.status {
    200 -> Ok(response.body)
    status -> Err("the weather service answered {status}")
  }
}
```

```
// tests/weatherTest.ifx
import weather

fn forecastRequest(city: String) -> HttpRequest {
  httpRequest::HttpRequest(
    method: httpMethod::Get,
    url: "https://api.example.com/weather?city={city}",
    headers: [],
    body: "",
  )
}

pub fn readsTheForecast() -> Result(Unit, String) {
  let response = httpResponse::HttpResponse(status: 200, headers: [], body: "sunny")
  let net = test::net([entry::Entry(key: forecastRequest("Lisbon"), value: Ok(response))])
  test::equal(weather::describe(net, "Lisbon"), Ok("sunny"))
}

pub fn reportsAnErrorStatus() -> Result(Unit, String) {
  let response = httpResponse::HttpResponse(status: 503, headers: [], body: "")
  let net = test::net([entry::Entry(key: forecastRequest("Lisbon"), value: Ok(response))])
  test::equal(weather::describe(net, "Lisbon"), Err("the weather service answered 503"))
}

pub fn passesOnFailedConnection() -> Result(Unit, String) {
  let problem = "cannot send GET https://api.example.com/weather?city=Lisbon: timeout"
  let net = test::net([entry::Entry(key: forecastRequest("Lisbon"), value: Err(problem))])
  test::equal(weather::describe(net, "Lisbon"), Err(problem))
}
```

  The checks every host makes before a request leaves (0031, section 4: the URL, the body of a
  `GET`, the header names) still run first, with the same messages. A request that fails them is
  an `Err` for the code under test, as in the CLI, and it needs no entry: it never reaches the
  fake. Each entry answers one request: a request sent twice needs two entries, used in the
  order listed.
- **`Process`**: the key is the command followed by its arguments, as one list
  (`["git", "status", "--short"]`), and the value is what `process.run` returns, an
  `Ok(ProcessOutput)` (any exit code) or an `Err`. No new type: `ProcessOutput` already exists
  and the key is what a program would type, without a shell (0030). Each entry answers one call,
  in the order listed. `process.setExitCode` is recorded (section 3).
- **`Files`**: each entry is a path and the content of the file there. The paths are opaque
  text, compared exactly, as in the playground's in-memory files, which this is: the same
  behavior, starting from the list the test wrote instead of from nothing. `files.write` creates
  or replaces a file in the fake, and a later `files.read` sees it. A path that is not in the
  list and was not written does not exist, and reading it gives the same `Err` as the
  playground's files give for a missing file. Two entries with the same path are an error in the
  test (`test::files: the path "notes.txt" is configured twice`).
- **`Env`**: the arguments, and the variables as entries of name and value. A variable that was
  not configured is `None`. Two variables with the same name are an error in the test, as for
  `Files`.
- **`Console`**: the lines of `input`, given one per `console.readLine()` call; after the last,
  `None`, the same as the end of the input of a real terminal. `print` and `printError` are
  recorded (section 3).
- **`Clock`**: one instant and one zone, returned by every call. A clock that moves is left out
  (section 3).
- **`Random`**: the integers, given one per `random.int` call, and the floats, one per
  `random.float` call, each list in the order written. The test chooses the numbers; nothing is
  derived from a seed, so nothing has to be looked up to know what a test will see. An integer
  outside the range that `random.int` was asked for (`random.int(1, 7)` given `9`) fails the
  test, because the real `Random` could never return it. The same holds for a float outside
  `0.0` (included) up to `1.0` (not included), checked when `random.float` hands it out:
  `test::random: random.float was given 1.0, the 1st float configured, which it could never
  return (it gives 0.0 up to, but not including, 1.0)`.

### 3. The test checks what the code did, by reading the fake with values

Decided now:

- **`Net` and `Process`**: the list of entries is the check. A call that is not in the list
  fails the test (section 4), and an entry that was never used fails it at the end (below), so
  "the request was sent exactly as written, once" is already verified by the test's own setup.
  There is nothing to query afterwards.
- **`Files`**: the test reads what was written with `files.read`, the function the code under
  test uses. No new function: `test::equal(files.read("notes.txt"), Ok("buy milk"))`.
- **`Console`**: two functions, `test::output(console: Console) -> List(String)` and
  `test::errorOutput(console: Console) -> List(String)`. Each returns what was passed to
  `console.print` (or `console.printError`), one item per call, in order, without the line
  break the call adds. The two streams stay separate, as in SPEC 12.2.
- **`Process`**: `test::exitCode(process: Process) -> Option(Int)`, the last code set with
  `process.setExitCode`, or `None` if none was set. A code outside 0 to 255 is still the fatal
  error of 7.3.
- **Exchanges and numbers that must all be used.** At the end of a test that returned `Ok`, a
  `Net` or `Process` entry that was never matched, and a `Random` number that was never handed
  out, fail the test: `test::net: 1 of 2 exchanges was never used: GET
  https://api.example.com/weather?city=Porto`. It is the rule of the language for unused things
  (SPEC 1, 0008) applied to a test: a configured answer that the code never asked for is a line
  that does not belong, or a call the code forgot. Lines of `Console` input, files, variables
  and the clock are facts about the world, not events to expect, and may go unused. A test that
  returned `Err` keeps its own message.

```
pub fn printsTheTotal() -> Result(Unit, String) {
  let console = test::console([])
  report::printTotal(console, [1, 2])
  test::equal(test::output(console), ["total: 3"])
}

pub fn savesTheNote() -> Result(Unit, String) {
  let files = test::files([])
  notes::save(files, "notes.txt", "buy milk")?
  test::equal(files.read("notes.txt"), Ok("buy milk"))
}
```

Left out on purpose:

- **Counting and ordering calls across capabilities** ("`printError` was called twice", "the file
  was written before the request was sent"). The lists above check the calls that matter
  because they change the outcome (a request, a program run); a test that needs the rest can
  return it from the code under test, as a value, which is how the rest of the language is
  tested.
- **A log of every call** (`test::calls(capability)`), with entries for reads of the clock or
  numbers of `Random`. It would be a second, free-form way to check what `Net` and `Process`
  already check by their lists, and it would have to invent a type for each capability's calls.
- **A clock that moves**, and failures injected into files (a full disk, a permission error):
  `test::clock` gives one instant, and the fake `Files` never fails a write. Both are
  candidates when a real test needs them; the first would be a list of instants read one per
  call, as `Random` reads its numbers, which is compatible with this decision.
- **Directories.** `Files` in a fake has paths and content, nothing else, as in the playground.

### 4. An interaction the test did not configure fails the test

A call that the test did not configure is a **fatal error of the test** (7.3): the test stops
and is reported as failed with a message that names the call and lists what was configured. The
fake never invents an answer, and it never returns an `Err` that the code under test could
handle or swallow and then pass by accident.

```
FAIL tests/aTest.ifx readsTheForecast
  fatal error: test::net: unexpected request at tests/aTest.ifx:15:14
    POST https://api.example.com/weather?city=Lisbon
  expected one of these (none used yet):
    GET https://api.example.com/weather?city=Lisbon
0 passed, 1 failed
```

(This is the output of `inflexible test`. An earlier draft of this section showed `test
weatherTest::readsTheForecast failed: ...`, which is not what the command prints.)

The cases:

- `net.send` with a request that is not (or no longer) in the list, `process.run` with a command
  that is not in the list, `random.int` or `random.float` after the numbers ran out (`test::random:
  random.int was called a 3rd time, but only 2 integers were configured`), an integer or a
  float out of range, and a fake given two entries with the same path or variable name.
- Not failures, because the fake is correct and not missing something: `files.read` of a path
  that does not exist (an `Err`, which is what a missing file is, for the code to handle),
  `env.variable` of a name that was not configured (`None`), and `console.readLine` at the end
  of the input (`None`). These are states of the world that the test described by omission,
  and the real capability has the same value for them.

### 5. Tests no longer ask for capabilities as parameters

**The test versions are removed.** A test (`pub fn` in `tests/`) takes no parameters at all:
`pub fn name() -> Result(Unit, String)`. A parameter of a capability type in a test is an error,
and its help says to build the capability with `test::console([])` (or the function of that
capability). Helpers without `pub` may take capabilities like any function; they are handed the
fakes by the tests.

The alternative was to keep the parameters and have fakes as a second, optional way. That is two
ways to get a `Console` in a test, and the first is exactly what the requirement forbids: a
`Clock` that says 2000-01-01 and a `Net` that refuses are pre-configured behavior that a reader
of the test has to know, in a place the test does not show. With one way, the test says
`test::clock(...)`, and the date is on the page. A test that only passes a capability through
and does not care what it does writes `test::console([])` or `test::net([])`, and the fake then
does only what nothing configured: no input, and every request a failure.

Consequences of removing them, all of which make tests the same in every host:

- `inflexible test` no longer touches the real file system or environment. Today a test that
  asks for `Files` reads the machine's files in the CLI and memory in the playground; with a
  fake `Files` both are the same, and a test cannot pass on one machine and fail on another
  because of a file.
- The fixed clock and seed, the console without input and the refusing `Process` and `Net`
  stop being rules of the runner: each is what `test::clock`, `test::random`, `test::console`
  and `test::process`/`test::net` with an empty list give when the test asks for it.
- The test that needs the real world does not exist. A check of the real host (the real files,
  the network) is an end-to-end test of the CLI, outside the language's tests, as for the
  tests of `inflexible` itself.

### 6. The state of a fake lives in the test host, and tests stay isolated

A fake is an immutable value, like any capability: it has no fields to read and is not data
(3.1). What changes when a fake is used (the lines printed, the files written, the entries
used) is state **inside the test host**, which the value refers to, as a real capability refers
to the terminal or the network. No program can reach that state except through the capability's
own functions and the `test::` functions above; there is no global, and nothing is set outside
a test's own code.

- Each call of a `test::` builder makes a new fake with its own state. Two fakes made by the
  same call of the same function are two fakes. A fake used in several places of one test is
  one shared fake, as a console is one console however many functions print to it.
- The host of each test starts empty and is dropped when the test ends, whatever the result,
  after the check for unused entries (section 3). A fake cannot be reached from another test,
  because tests run one at a time and nothing survives from one to the next (SPEC 12.2,
  "isolated from each other").
- Tests are deterministic: a fake's answers come only from the lists the test wrote and from
  the order of the calls, which is the order of evaluation (strict and left to right). No fake
  reads the real clock, the disk, the environment or the network, or depends on how long
  anything takes.
- A function without capabilities is still pure. `test::net(...)` takes no capability, and two
  calls make two fakes with separate state; that is observable only through the fake, which
  does nothing until used, and only inside `tests/`. It is the one place in the language where
  a function with no capability parameter gives a value with an identity, and the reason it
  is acceptable is the same as for `main` receiving a capability: the capability is the
  effect, and it is the value that is passed.

### 7. The playground and the CLI

The fakes are part of the interpreter, not of a host: the natives of each capability function
act on the fake when the value is a fake, and ask the host (real terminal, real files, the
browser) only for a real one. So `inflexible test`, the playground's exercise checker and the
in-memory host of the examples run the same tests with the same results, and **nothing in a test
needs the network, the disk or the terminal**. The playground's `Net` keeps returning its `Err`
for a program (0031), which a test no longer sees: a test there can give a response to a request
without any network and without CORS, as in the CLI.

The hidden tests of exercises can use the fakes too. An exercise about an API can be checked
fully in the browser by a test that gives the response, which decision 0031 could not offer.

### Out of scope

- **Fake databases.** There is no database capability yet (0027 sketched `Postgres` and
  `MongoDB`). When one exists, its fake follows this decision: a `test::` function that takes
  what the test says exists, a fatal error for a query nobody configured, and the same value
  passed down. That decision will say what the lists hold; this one adds nothing for them.
- **Substituting capabilities in `main`.** Nothing here changes what `main` gets; only tests
  build capabilities.
- **Fakes for things that are not capabilities.** A function that is pure is tested by calling
  it.

## Alternatives considered

- **Keep the test versions and add fakes** (tests may ask for a parameter or build a fake).
  Two ways to get a `Console` in a test, and the default way has implicit behavior (a date, a
  seed, a refusing network) that the test does not show. See section 5.
- **Pre-configured fixtures**: the runner supplies a canned `Net` with responses for known URLs,
  a standard `Files` with sample files, a set of environment variables. The test's result then
  depends on something that is not in the test or the code under test, the fixture has to be
  discovered, and it changes for every test when someone edits it. The requirement rules it
  out, and so does a table in a file that the runner reads: it is the same thing with a path.
- **A mock-builder DSL with matchers** (`mock::net().expect(get(url)).times(2).returns(...)`,
  `anyString()`, verification calls). A second way to write values that constructors and lists
  already write, with a method chain and a vocabulary of matchers and cardinalities to learn;
  matchers also make a test pass for requests it did not mean to allow. Equality on a complete
  request is stricter and is the only match there is.
- **A way to substitute capabilities globally** (`test::useNet(fake)`, or a config file that
  says which fake the runner gives). Hidden mutable state, which the language does not have,
  that the code under test reads without receiving it: the opposite of 0027, where a function
  shows what it uses in its parameters. It would also break isolation, as one test's setting
  could leak into the next, and would make the same function call behave in two ways depending
  on where it runs.
- **Fakes as functions**: `test::net(fn(request) { ... })`, a handler that answers. The most
  general form, and one more way to write each answer than a list (a `match` on the request,
  with a default arm that invents a response for anything unexpected, which is exactly what this
  decision forbids). Functions cannot be compared, shown or checked for use, so "the entry was
  never used" and the list of what was expected in the error could not exist.
- **A fake as a constructor or a `test` type** (`test::FakeNet(...)`, a type with its own
  methods). Capabilities are not traits: `net.send` takes a `Net`, so a `FakeNet` would have to
  be a `Net`, and a constructor of `Net` is the thing SPEC 4.6 forbids. The builder function
  gives a `Net` without one.
- **Configure a fake after building it** (`test::expect(net, request, response)` that returns
  a new fake, or changes one). A chain of calls to read in order where a list reads at once; and
  "changes one" is mutation. A list is the configuration and is complete on one screen.
- **Partial matching or a default response** (`test::net([...], fallback: Ok(...))`, or the
  last entry answering all). An unexpected request returns something invented, and the test
  passes for a reason it does not say.
- **Keep the seed for `Random`** (`test::random(seed)`). The test would not know the numbers
  without running it, and a change in the generator would change every test. Numbers written in
  the test are read at once.
- **Return `Err` for an unexpected request** instead of failing the test. The code under test
  often handles an `Err` (it prints the problem, falls back) and the test may then pass without
  the request it was meant to check.
- **Use the real host in tests, with a flag** (`inflexible test --real`). Tests would depend on
  the machine, and a flag is a second mode of the runner.
- **Record and replay** real responses to a file. The responses live outside the test, and a
  recording needs the real network once and is a fixture with another name.

## Consequences

- **Tests that ask for capabilities change.** A test with a `Console`, `Clock`, `Files`, `Env`
  or any other capability parameter is an error and is rewritten with the builder of that
  capability. Every example, exercise and test of the repository that does so is rewritten in
  the same commit; the gain is that they read the same in every host.
- **Code under test does not change.** A function that takes `net: Net` is tested with a fake
  exactly as it is called with the real one. The design of 0027 (capabilities passed down) is
  what makes the fakes possible, and this decision depends on it.
- **Tests get longer by what they configure**, and that is the point: what the fake does is in
  the test. A shared request or response is a private helper of the test file (as
  `forecastRequest` above), not a fixture of the runner.
- **Ten new functions.** The `test` module grows from `equal` to `equal` plus the seven builders
  of section 1 and `output`, `errorOutput` and `exitCode`.
  Every capability has one builder, each result is the capability's own type, and none of it can
  be used outside `tests/`.
- **Error messages** of the fakes follow the style of 0031's: name the call, say why it failed
  and list what was configured. An unused entry is reported with the same request text.
- **A fake does not check what the real host would**: a real `Files` fails a write in a missing
  directory and a real network takes time. The fakes are for the logic of the program, not for
  the host; the host's behavior is checked by the host's own tests.
- **Databases** (a future capability) will follow this decision, with an ADR of their own for
  what their configuration lists hold.

## What changes

(Not implemented by this decision; this is what it takes.)

- **SPEC.md**: 4.10 (the hosts: the test versions are gone); 12.2 (a test takes no parameters,
  the test versions and their paragraph are replaced by the fakes, the example changes to
  `test::console([])` and `test::output`); 11.5 stays; 13.2 (`test`: the new functions with
  signatures and the rules of each; the paragraph of `clock` about the fixed clock in tests and
  `random` about the fixed seed; the note in `net` that tests refuse); 9 (a row: "a test
  version of a capability, asking for a capability in a test" becomes "`test::console`,
  `test::net` and the others"); 3.1 and 4.6 (a note that the test host makes fake capabilities).
- **Stdlib declarations** (`stdlib.rs`): the ten new functions in the `test` module, available
  only in `tests/` like `equal`; the signatures use `Entry`, `Instant`, `Zone`, `ProcessOutput`,
  `HttpRequest` and `HttpResponse`, which exist.
- **Type checker**: a test with parameters is an error, with the help above; the messages of
  decision 0029 that say "the test `name`" and list the capability order lose their test case.
- **Interpreter and test host** (`inflexible-eval`): a capability value gains a fake variant that
  refers to state in the test host; the natives of every capability method dispatch on it; the
  state (printed lines, files, entries and their use, numbers handed out, exit code) is dropped
  with the test; the end-of-test check for unused entries; a fatal error of the test for an
  unconfigured call, shown with the stack trace like the others (0030). `BufferedHost` and the
  CLI's test host lose their refusing versions of `Net` and `Process`, the fixed clock, seed and
  empty `Console`.
- **Playground**: the exercise checker runs the same code; exercises and examples that used
  capabilities in tests are rewritten; completions for the `test::` functions.
- **Tests**: unit tests of each fake (answers, unused entries, duplicates, out of range) and of
  the messages; a test of a test that asks for a capability parameter; CLI and WebAssembly
  tests that the same test gives the same result in both.
- **Decisions and notes**: 0029 and 0031 gain `Status: ... replaced in part by 0032` and their
  references to tests' default capabilities get a pointer here; CANDIDATES.md drops "Mocks for
  capabilities" (the part about databases goes to the database capability's candidate).

## Open question

- Whether a test may call `main` of a module with fakes (`app::main(console, net)`), so that a
  whole program is tested end to end. `main` is a `pub fn`, so the rules seem to allow it, but
  the entry point has rules of its own (4.10) and this decision does not change them.
