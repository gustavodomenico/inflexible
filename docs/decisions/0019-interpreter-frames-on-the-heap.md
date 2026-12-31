# 0019. Interpreter frames on the heap

- Status: accepted
- Date: 2026-12-30

## Context

0004 leaves recursion as the only way to repeat, and 0014 made the interpreter recurse in Rust
for every non-tail call. Its depth was bounded by the native stack, which differs per host: the
CLI ran programs on a 1 GiB thread to allow 50,000 nested calls, and the playground stopped at
200, because WebAssembly in a browser cannot grow or enlarge its stack. The same program could
run in the terminal and fail with "stack overflow" in the browser, and natural non-tail code
(`n + sum(n - 1)`, `[f(x), ..map(rest)]`) failed on inputs of a few thousand elements on the web.

## Decision

- **A machine with explicit continuations.** The evaluator is a loop over a step (evaluate an
  expression, or hand a value to the innermost continuation). What is left to do once a
  subexpression produces its value is a small continuation (24 bytes) on a heap stack; values
  already computed wait on one value stack shared by every call, where each call's frame lives.
  A call of the program never recurses in Rust: it pushes a continuation that remembers the
  caller's frame and moves on to the callee's body. Inside one body, evaluating subexpressions
  may still recurse in Rust, but only as deep as expressions are nested in the source.
- **Tail calls are detected dynamically.** When the innermost continuation is already a function
  boundary, the call is in tail position: the callee takes over the caller's frame and nothing is
  pushed. Tail calls stay guaranteed (between different functions and through function values
  too), run in constant memory and do not count towards the depth.
- **Leaves on the spot.** Locals, literals, function values and one-level operations on them
  (`n - 1`, `user.name`, `Some(x)`) are evaluated directly, without a continuation, and so are
  callbacks whose body is such an expression (`fn(x) { x * 2 }`). This keeps the machine as fast
  as the recursive interpreter it replaces.
- **One depth limit everywhere.** `max_depth` only bounds memory now, so the CLI and the browser
  share the same default, 2,000,000 nested calls (about half a gigabyte for plain recursion).
  Past it the run still ends with the fatal error "stack overflow", pointing at the call.
- **Native callbacks keep the native stack, with their own limit.** Native functions still call
  back into the program through `Context::call`, which runs a nested machine loop. Callbacks in
  progress at once are limited to 200 (`max_callback_depth`, also "stack overflow"), sized for
  the stack of a browser's Web Worker. `map`, `filter`, `find`, `fold`, `each`, `option::map`,
  `result::map` and `result::mapError` are also implemented in the machine: up to 8 nested
  callbacks they run natively (fastest), past that the machine runs them itself, so recursion
  through them is limited by `max_depth` only.
- **Deep values are dropped iteratively.** Dropping a value of a type of the program, or a
  closure, moves the values it alone owns to a worklist instead of recursing, so a million-long
  chain built by recursion can be released.
- **The CLI thread stack goes from 1 GiB to 256 MiB.** It is still larger than the default for
  what remains recursive in Rust: native callbacks (up to 200, a few KB each), parsing, and
  comparing or printing deeply nested values (about 0.5 KB per level in release builds).

## Alternatives considered

- **Growing the native stack on demand** (`stacker`, segmented stacks): not possible in
  WebAssembly, which is exactly where the limit hurt.
- **Running the interpreter on a bigger stack in the browser** (a larger shadow stack): only
  moves the limit, costs the memory up front, and the browser's own stack still bounds it.
- **A bytecode VM now**: it would also keep frames on the heap, but it is the bigger change
  planned for M7; this machine is a step towards it and keeps the IR unchanged.
- **Asynchronous or resumable native functions**, so that every callback goes back to the
  machine: changes the native interface (`NativeModule`, `Context`) for all of the stdlib.
  Running the common higher-order functions in the machine gets the same effect where it matters.
- **Running `sort` in the machine too**: a merge sort as continuations is possible, but recursion
  through a comparison function is rare, and the native sort is simpler and faster.

## Consequences

- Deep non-tail recursion costs heap memory instead of failing: about 250 bytes per level of
  plain recursion in WebAssembly and twice that natively. A runaway recursion uses about half a
  gigabyte before stopping.
- Recursion through `map` and similar takes two levels per call (the function and the callback).
- Each non-empty `List` allocates a whole `imbl` chunk (about 4 KB natively), so building a list
  per level of recursion (`[x, ..rest]`) costs far more memory per level than the frame itself.
- Nesting native callbacks of `sort` and the other natives not run by the machine is limited to
  200.
- Comparing and printing values, and dropping long `List`s, `Dict`s and `Set`s of nested values,
  still recurse in Rust as deep as the value is nested.
