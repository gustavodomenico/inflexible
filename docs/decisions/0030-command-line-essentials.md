# 0030. Command line essentials and stack traces

- Status: accepted; extended by [0031](0031-network-and-http-client.md) (a seventh capability,
  `Net`, after `Process` in the order)
- Date: 2027-01-01
- Extends: [0027](0027-effects-and-resources.md) and [0029](0029-leaner-syntax.md) (two more
  capabilities, `Random` and `Process`, and `console.printError`)

## Context

After 0029 a program reaches the world through four capabilities: `Console`, `Files`, `Env` and
`Clock`. That is enough for the examples, but not for the smallest real command-line tool:

- **No stderr.** `console.print` writes to stdout, and there is nothing else. A tool that
  reports a problem mixes it with its output, so `tool > out.txt` hides the problem and
  corrupts the file.
- **No exit code.** A program that runs to its end always exits with 0. A script, a `make`
  rule or a CI step cannot tell that the tool found a problem.
- **No other programs.** A tool cannot run `git` or a compiler and read what it printed.
- **No random numbers.** Dice, shuffling, sampling and simulations cannot be written. Seeding by
  hand from `clock.now()` would make every such program depend on the clock and every test
  depend on when it runs.
- **No stack traces.** A fatal error (SPEC 7.3) says where it happened, and nothing about how the
  program got there. A division by zero inside a helper called from ten places points at the
  helper. The ROADMAP had this under "Planned, not scheduled". Since 0019 the pending calls live
  in the interpreter's own stack (`Kont`), so the trace can be read from there when the error
  happens, at no cost to programs that do not fail.

Each of these has several common designs (an `exit` function, a shell string, a global random
function, traces on every error). The language allows one way to do each thing and reaches the
world only through capabilities (0027), so the choices below follow those two rules.

## Decision

### 1. `console.printError`

`console.printError(text: String) -> Unit` writes `text` and a line break to stderr. It belongs
to `Console` rather than a new capability: stdout and stderr are the same terminal, and a
program that can print can always report a problem.

- **CLI**: stdout is flushed before each stderr line, so when both go to the same terminal the
  lines come out in the order the program wrote them.
- **Playground**: stdout and stderr lines go to the output panel in the order they were written,
  and stderr lines are styled as errors (red). The wasm result carries each line with an `error`
  flag.
- **Tests**: the test `Console` captures stderr separately from stdout. A failing test shows both
  blocks, `output:` and `error output:`, after its message. A passing test shows neither.

### 2. `Process` and the exit code

A new capability, `Process`, with `process.setExitCode(code: Int) -> Unit`.

- `main` keeps returning `Unit`. The program always runs to its end and exits with the last code
  set, or 0 if none was set. There is no function that stops the program in the middle: every
  call returns to its caller, as everywhere else in the language (there are no exceptions, 7.3).
  A program that wants to stop early returns early, with `match`.
- **Only 0 to 255.** Exit codes are one byte on every system the CLI runs on; a larger code would
  be truncated by the system (256 becomes 0, a success). So a code outside 0 to 255 is a fatal
  error, `exit code must be between 0 and 255, found 256`, at the call. Truncating or clamping
  would turn a mistake into a different code without a word.
- **The codes belong to the program.** The CLI uses 1 (compile errors), 2 (a fatal error) and 101
  (a bug of inflexible), but only when the program does not run to its end: it did not compile,
  it stopped, or inflexible crashed. A program that runs to its end may set any code, 1, 2 and
  101 included, and the CLI exits with it. Reserving them would make a program unable to follow
  the conventions of the tools it imitates (`grep` exits with 1 when nothing matched, `diff` with
  1 when files differ). A fatal error after `setExitCode` still exits with 2: the program did not
  run to its end, and the code it had set described a run that did not happen.
- **Playground**: the run result has an `exitCode`. When it is not 0, the output ends with
  "exited with code N" and the console is marked as an error.
- **Tests**: `setExitCode` does nothing. A test passes or fails by the `Result` it returns.
  Range errors are still fatal, so a wrong code is caught in tests too.

Why a capability and not a return value of `main`: `main` returning `Int` would give two
signatures for `main`, and a program deciding its code deep in a helper would have to thread it
back to `main`. Why not `Console`: the exit code is about the process, not the terminal, and
`Process` is also where running other programs belongs (below).

### 3. `process.run`

`process.run(command: String, args: List(String)) -> Result(ProcessOutput, String)` runs
another program and waits for it.

- **No shell.** The command is looked up on the `PATH` and the arguments reach it exactly as
  given: no quoting, globbing, variables, pipes or redirection. A shell string
  (`run("git status")`) is a second language inside a string, different on every system, and the
  classic injection bug. Pipes and redirection are written in inflexible: pass
  `result.standardOutput` on.
- The child's stdin is empty (null), so a program that waits for input ends instead of hanging
  the parent. The parent's stdout is flushed first, so the output stays in order.
- **`Err` only when the program could not be started**: `cannot run gti: No such file or
  directory (os error 2)`. A program that ran and failed is an `Ok` with its exit code: whether
  a non-zero code is a failure is for the caller to decide (`grep`, `diff`).
- **`ProcessOutput`** is a stdlib record in a new module `processOutput`:
  `type ProcessOutput { pub ProcessOutput(exitCode: Int, standardOutput: String, standardError:
  String) }`. The names are full words, like every name in the stdlib. `exitCode` is the
  child's code, or 128 plus the signal number when a signal stopped it (what shells report, so
  the number means the same in a script). The outputs are text: bytes that are not UTF-8 become
  U+FFFD, like `console.readLine`. The constructor is `pub` (0029), so tests can build one; it is
  data (it can be serialized).
- **Playground and tests**: there are no other programs to run, so `run` returns
  `Err("cannot run git: the playground cannot run other programs")` and
  `Err("cannot run git: tests cannot run other programs")`. An `Err` is what a program already
  has to handle (the command may not be installed), so a program that handles it works in both.
  A test that needs a command's output tests the function that reads a `ProcessOutput`, built
  by hand.
- There is no example of `process.run` in the playground, since it can never succeed there; the
  SPEC shows one.

### 4. `Random`

A new capability, `Random`, with two methods and nothing else:

- `random.int(start: Int, end: Int) -> Int`: from `start` up to but **not including** `end`,
  every number equally likely. It excludes the end like `list::range` and `list::slice`, the one
  convention for ranges in the language (and 0023 decided against inclusive ranges). A die is
  `random.int(1, 7)` and an index `random.int(0, xs.length())`. An empty range (`end <= start`)
  has no number to return, so it is a fatal error, `empty range: random.int(3, 3) has no numbers;
  the end must be greater than the start`: returning an `Option` would push a `match` into every
  call for a mistake that is always a bug, and swapping or clamping would hide it. `Int` has
  arbitrary precision, so the range may be wider than 64 bits; numbers are drawn by rejection
  (as many random bits as `end - start - 1` has, drawn again while too large), with no bias.
- `random.float() -> Float`: at least `0.0` and less than `1.0`, the top 53 bits of one step, so
  every multiple of 2^-53 in the range is equally likely.
- No `choice`, `shuffle`, `bool`, `gaussian` or seeding function: each is a few lines on top of
  `int` and `float`, and the example *Dice and shuffling* writes a shuffle. A seed is the host's
  business (below), so programs cannot make their own numbers predictable or depend on a
  particular generator.
- **The generator** is xoshiro256** seeded through SplitMix64, implemented in
  `inflexible-eval/src/random.rs` (about 120 lines with its comments, no new dependency). Unit
  tests compare it with the outputs of the reference implementations. It is not meant for
  cryptography, and the SPEC says so.
- **Seeds**: the CLI seeds it at the first use from the operating system, without a dependency:
  the keys the standard library already draws from the OS for `HashMap` (`RandomState`), mixed
  with the time and the process id. Tests and the in-memory host of the examples use a fixed
  seed (0), so a test that takes a `Random` sees the same numbers on every run and an example's
  expected output never changes. The playground passes a seed from the browser
  (`crypto.getRandomValues`, 53 bits, the integers a JavaScript number holds exactly) with each
  run.

### 5. The order of the capabilities

`Console`, `Files`, `Env`, `Clock`, `Random`, `Process`. The four existing ones keep their
places, so no program changes; the new ones go at the end, `Random` (reads something from the
world, like `Clock`) before `Process` (acts on the world beyond the program). Every rule,
message and document that lists the order reads it from one constant in `stdlib.rs`
(`CAPABILITY_ORDER`), and the type checker's "is this a capability" tests read the list
`CAPABILITIES`, so the next capability changes one place. Like the others, `Random` and
`Process` have no constructors, are not data and have no `toString`.

### 6. Stack traces for fatal errors

A fatal error shows the calls that led to it, innermost first:

```
fatal error: division by zero at main.ifx:14:3
in `perPerson` at main.ifx:14:3
called from `describe` at main.ifx:9:20
called from a lambda in `main` at main.ifx:4:39
called from `main` at main.ifx:4:3
```

- **Where**: in the CLI as notes of the error diagnostic, on stderr, for `run` and for failing
  tests; in the playground as lines under the error, each location a link that moves the editor
  to that line. The exercise checker's one-line report is unchanged.
- **Collected only when the error happens.** Each pending call's continuation (`Kont::Call`,
  `Kont::Exit`, `Kont::Constant`) now also records which function or constant the caller was
  running (a `u32` code) and the span of the call. When a fatal error unwinds, the interpreter
  reads those frames into the trace. A program that does not fail pays one extra word per
  frame (the continuation stays 24 bytes), and nothing is formatted.
- **Names**: a function as declared, without its module; a lambda as "a lambda in `f`", `f`
  being the function it was written in (a lambda has no name, and its location says which one);
  a constant as "the constant `name`".
- **Tail calls are absent**: a call in tail position replaces its caller's frame (6), so the
  trace shows the calls still waiting for a result, not every call made. Reconstructing them
  would mean keeping a record of every tail call, which is what lets tail recursion run in
  constant space. The SPEC (7.3) says so.
- **Recursion is collapsed**: consecutive identical lines (direct recursion from the same call
  site) become one, "called from `sum` at main.ifx:12:14, repeated 1,999,998 times".
- **Bounded size**: a trace keeps its first 20 and last 10 lines, with "... N more calls ..."
  between them. Mutual recursion, which does not collapse, still gives at most 32 lines (the
  error, 20 calls, the count and 10 calls), and collecting it keeps at most 30 frames however
  deep the stack is.
- **No trace for `Err`**: a `Result` is a value the caller handles (7.2), not an error of the
  program. Its context is added with `mapError`.
- An error in `main` itself, or in the test function itself, has no caller and shows no trace:
  the error's own location already says everything.
- Natives that call back into the program (`each`, `sort`, `fold`...) show the call of the
  native as the caller of the callback, so a lambda passed to `each` is "called from `main` at"
  the `each`.

## Alternatives considered

- **`process.exit(code)`, stopping the program.** The usual design, and the reason for the rest
  of this decision: it is a second way to leave every function, skips what the callers would do
  after, and makes "a function returns to its caller" false. `setExitCode` plus running to the
  end keeps one way to leave a function.
- **`main` returns `Int` or `Result(Unit, String)`.** Two signatures for `main`, or an implicit
  mapping from `Err` to a code and a message. Rejected for the same reason as above and because
  the code would have to be threaded back to `main`.
- **Wrapping or clamping exit codes outside 0 to 255; reserving 1, 2 and 101.** Both turn a
  mistake or a convention into a different behaviour without saying so.
- **`printError` in a separate `Stderr` capability.** A capability that every program that
  prints also needs is not a permission worth separating.
- **A shell string for `process.run`.** See above: a language inside a string, different on
  each system, and an injection bug waiting to happen.
- **`process.run` returning `Err` for a non-zero exit code.** Then a program could not read
  `diff`'s output, and the meaning of the code depends on the program.
- **An inclusive `random.int(1, 6)`.** Reads well for dice, but would be the only inclusive range
  in the language; `random.int(0, xs.length())` would need a `- 1` everywhere.
- **`random.int` returning `Option(Int)`.** An empty range is always a bug, like a division by
  zero.
- **A `seed` method, or `random::fromSeed(n)`.** Programs could then make their numbers
  predictable in production or depend on one generator's sequence. Tests already get a fixed
  seed.
- **A generator crate (`rand`).** A large dependency for about 120 lines of code; the
  repository avoids new dependencies, and the numbers for a seed must be the same in the CLI and
  in wasm.
- **Traces for every error, or collected eagerly.** Keeping a shadow stack of names while
  running costs every program; `Err` traces would need a trace inside a value.
- **Showing tail calls.** See above: it would undo constant-space tail recursion.

## What changes

- **Stdlib declarations** (`stdlib.rs`): `console::printError`; new modules `random`, `process`
  and `processOutput` (with `ProcessOutput`); `CAPABILITIES` has six entries and
  `CAPABILITY_ORDER` is the text every message uses.
- **Type checker**: `Random` and `Process` are prelude types without constructors; the checks
  that name capabilities use `CAPABILITIES`; the order messages read `CAPABILITY_ORDER`.
- **Interpreter** (`inflexible-eval`): the generator (`random.rs`); the natives of `random`,
  `process`, `processOutput` and `printError`; the `Host` trait gains `print_error`, `random`,
  `set_exit_code` and `run_process`. `SystemHost` writes stderr, keeps the exit code, seeds from
  the OS and runs programs without a shell; `BufferedHost` captures stderr, keeps the exit code,
  uses the fixed seed and refuses to run programs. The continuations record the caller and the
  call site; `Fatal` has a `trace` and `trace_lines(program)` turns it into lines.
- **CLI**: exits with the program's code; shows traces for `run` and failing tests; failing
  tests show their error output; the test host ignores `setExitCode` and refuses `run`; the help
  text explains how a program's code relates to the CLI's codes.
- **WebAssembly and playground**: the run result carries output lines with an `error` flag, the
  exit code and the trace (text, location, and what follows the location); `run` takes a seed,
  which the playground draws from `crypto.getRandomValues`; the output panel styles stderr,
  shows "exited with code N" and the trace with links; completions, the cheat sheet and the
  capability order were updated.
- **Examples**: a new category, *The command line*, with *Dice and shuffling* (`Random`),
  *Errors and exit codes* (a tool that validates its arguments, reports problems with
  `printError` and sets the exit code) and *Stack traces* (a fatal error inside a helper called
  from a lambda). An example may now have `errors.txt` (its stderr) and `exit.txt` (how it ends:
  `exited with code N`, or the fatal error with its trace), both checked by the examples test and
  shown in the playground's expected output. Examples run on the in-memory host, so the clock
  and the random numbers are fixed there.
- **SPEC**: 3.1, 4.6, 4.10 (the table, the order, the hosts and the exit code), 7.3 (the two new
  fatal errors and stack traces), section 9, 12.1 (exit codes), 12.2 (the test versions of the
  new capabilities and of stderr) and 13.2 (`console`, `random`, `process`, `processOutput`, the
  playground paragraph and the data types). The README, ROADMAP (M6h) and the notes on 0027 and
  0029.
- **Tests**: the generator against reference outputs; each native; the host capture of stderr;
  type fixtures for the new order and for the new capabilities not being data; CLI end-to-end
  tests for the exit code (3, out of range, after a fatal error), stderr staying on stderr, the
  trace in `run` and in failing tests, recursion collapsed in a deep trace, OS-seeded numbers
  and `run` without a shell; wasm tests for stderr order, the exit code, the playground's
  `process.run` error, the seed, the trace's shape and locations; interpreter tests for the
  trace (shape, no trace in `main`, recursion collapsed, tail calls absent, lambdas named, sort
  callbacks, across modules, constants, bounded size, the step limit).
