# Experiment: recursion in generated Rust

Date: 2026-12-31. Machine: macOS, Apple M4 (arm64), rustc 1.101.0. Standard library only, no
crates. Medians of 5 to 9 runs; depth limits found by bisection, accurate to about 1%.

## Question

The candidate "Rust code generation" ([CANDIDATES.md](../../CANDIDATES.md)) would emit a Rust
project from the IR. The language has no loops, so all repetition is recursion, and Rust does not
guarantee tail-call elimination and has a fixed stack. The interpreter handles 2,000,000 nested
non-tail calls and runs tail calls in constant memory (decision 0019). Can generated Rust reach the
same limits, and at what cost?

## The programs

Written in the syntax of the time of the experiment (`pub fn main() -> Unit` and `io::print`, before
decision 0027):

```
fn sumTo(n: Int, total: Int) -> Int {        // tail recursion
  match n { 0 -> total  _ -> sumTo(n - 1, total + n) }
}

fn sumTo(n: Int) -> Int {                    // non-tail recursion
  match n { 0 -> 0  _ -> n + sumTo(n - 1) }
}

fn isEven(n: Int) -> Bool {                  // mutual tail recursion (isOdd calls isEven)
  match n { 0 -> True  _ -> isOdd(n - 1) }
}
```

## The Rust variants

All of them are in [variants.rs](variants.rs); the scripts that measured them are
[maxdepth.sh](maxdepth.sh) and [bench.sh](bench.sh). The scratch project was a plain `cargo`
project with `std` only.

**A. Naive translation**, a direct recursive function:

```rust
fn sum_to(n: i64, total: i64) -> i64 {
    match n { 0 => total, _ => sum_to(n - 1, total + n) }
}
```

**B. A self tail call as a `loop`**, the usual compiler transformation (the new arguments are
computed before any parameter is assigned):

```rust
fn sum_to(mut n: i64, mut total: i64) -> i64 {
    loop {
        match n {
            0 => return total,
            _ => {
                let (n2, t2) = (n - 1, total.checked_add(n).expect("integer overflow"));
                n = n2;
                total = t2;
            }
        }
    }
}
```

**C. A trampoline**, for tail calls that are not self calls:

```rust
enum Step { Done(i64), Call(i64, i64) }

#[inline(never)]
fn sum_to_step(n: i64, total: i64) -> Step {
    match n {
        0 => Step::Done(total),
        _ => Step::Call(n - 1, total.checked_add(n).expect("integer overflow")),
    }
}

fn run_sum(mut n: i64, mut total: i64) -> i64 {
    loop {
        match sum_to_step(n, total) {
            Step::Done(v) => return v,
            Step::Call(a, b) => { n = a; total = b; }
        }
    }
}
```

For mutual recursion, an enum of the pending calls (variant C2):

```rust
enum Step { Done(bool), IsEven(i64), IsOdd(i64) }

#[inline(never)]
fn is_even(n: i64) -> Step { match n { 0 => Step::Done(true), _ => Step::IsOdd(n - 1) } }
#[inline(never)]
fn is_odd(n: i64) -> Step { match n { 0 => Step::Done(false), _ => Step::IsEven(n - 1) } }

fn run(mut s: Step) -> bool {
    loop {
        s = match s {
            Step::Done(v) => return v,
            Step::IsEven(n) => is_even(n),
            Step::IsOdd(n) => is_odd(n),
        }
    }
}
```

and with function pointers, for calls through function values (variant C3):

```rust
enum StepFp { Done(bool), Call(fn(i64) -> StepFp, i64) }
fn run_fp(mut s: StepFp) -> bool {
    loop { match s { StepFp::Done(v) => return v, StepFp::Call(f, n) => s = f(n) } }
}
```

**D. Dynamic values**, closer to what generated code needs when types are not known statically:
`enum Value { Int(i64), Bool(bool), Str(String), Unit }` behind `Rc`, with a fresh `Rc<Value>` for
every new value, in the non-tail, loop and trampoline forms.

## Results

### Depth

| Variant | Main thread, 8 MiB | 256 MiB thread | 1 GiB thread | Bytes per frame |
|---|---|---|---|---|
| Release, A tail (wrapping or checked add) | 400M or more (LLVM made a loop) | 400M or more | 400M or more | none |
| Release, A non-tail, wrapping add | 400M or more (LLVM rewrote it) | 400M or more | 400M or more | none |
| Release, A non-tail, checked add | 260k | 8.38M | 33.5M | 32 |
| Release, A `isEven`/`isOdd` | 400M or more | 400M or more | 400M or more | none |
| Debug, A tail | 104k to 130k | 3.3M to 4.2M | 13.3M to 16.8M | 64 to 80 |
| Debug, A non-tail, checked | 173k | 5.57M | 22.3M | 48 |
| Debug, A mutual | 173k | 5.57M | 22.3M | 48 |
| Release, D non-tail (`Rc`) | not measured | 4.19M | 16.8M | 64 |
| Debug, D non-tail (`Rc`) | not measured | 1.86M | 7.42M | 144 |

For comparison, the interpreter's limit is 2,000,000 nested non-tail calls.

### 2,000,000 nested non-tail calls (maximum resident memory)

| Variant | 8 MiB main thread | 256 MiB thread | 1 GiB thread |
|---|---|---|---|
| Release, bare `i64` (A, checked) | stack overflow | works, 66 MB | works, 66 MB |
| Release, `Rc<Value>` (D) | stack overflow | works, 226 MB | works, 226 MB |
| Debug, bare `i64` | stack overflow | works, 98 MB | works, 98 MB |
| Debug, `Rc<Value>` | stack overflow | **stack overflow** (144 B x 2M) | works, 386 MB |

The stack is touched lazily: asking for 1 GiB costs nothing until it is used (the same resident
memory for 256 MiB and 1 GiB). The interpreter uses 232 MB for 1,000,000 nested calls.

### Time (release)

100,000,000 calls for the tail cases, 1,000,000 for the non-tail ones. The interpreter is the
release build of `inflexible`.

| Case | Rust | Interpreter | Interpreter / Rust |
|---|---|---|---|
| A tail, checked (LLVM loop) | 53 ms | | |
| **B** loop, checked | 47 ms | 24.3 s | about 520x |
| **C** `sumTo` trampoline | 354 ms | 24.3 s | about 69x |
| `isEven`, A (a tail jump) | 48 ms | 14.7 s | about 305x |
| **C2** `isEven`, `enum` trampoline | 124 ms | 14.7 s | about 118x |
| **C3** `isEven`, function pointers | 354 ms | 14.7 s | about 42x |
| **D** loop with `Rc<Value>` (`sumTo`) | 4.32 s | 24.3 s | about 5.6x |
| **D** trampoline with `Rc<Value>` (`isEven`) | 2.02 s | 14.7 s | about 7.3x |
| A non-tail, 1M, 256 MiB thread, checked | 13.1 ms | 280 ms | about 21x |
| **D** non-tail, 1M, `Rc<Value>` | 66 ms | 280 ms | about 4.2x |

Cost per call in Rust: about 0.5 ns for the loop (B), 1.2 ns for the `enum` trampoline and 3.5 ns
for the function-pointer one (2.5x to 7x the loop), and about 43 ns per iteration with `Rc`
allocation for `sumTo` (two allocations) and 20 ns for `isEven`. The interpreter takes about
243 ns per tail iteration of `sumTo` and 147 ns per `isEven` call.

## Conclusions

- **Generated Rust can reach the interpreter's limits.** 2,000,000 nested non-tail calls work on a
  spawned thread with a large stack: 256 MiB is enough for 32-byte and 64-byte release frames.
  Reserving 1 GiB or more is free until used. The generated `main` should run on a thread created
  with `thread::Builder::stack_size(...)`. The 8 MiB main thread allows only about 260k release
  frames and 130k to 170k debug frames.
- **Unbounded tail calls work with two techniques.** A self tail call becomes a `loop` (the
  fastest variant). Mutual and general tail calls use a trampoline, 2.5x to 7x the cost of the
  loop and still 40x to 120x faster than the interpreter on bare `i64`.
- **The compiler cannot rely on LLVM.** In release, LLVM turned the self tail call into a loop and
  the mutual calls into jumps, but Rust does not guarantee it, and debug builds do not do it
  (64 to 80 bytes per frame, overflow at about 13M on 1 GiB). The loop or the trampoline has to
  be emitted always.
- **Boxing is the real cost, not recursion.** With `Rc<Value>` the tail loop is about 90x slower
  than with `i64`, though still 4x to 7x faster than the interpreter. Generated code should keep
  statically known `Int` values unboxed.

## Surprises and limits of the experiment

1. **LLVM removed the "non-tail" recursion** when it used wrapping `i64` addition: release builds
   reached 400M deep in about 0 ms (an accumulator or a closed form). Only with overflow-checked
   addition did a real 32-byte frame appear, so every number above uses checked addition. A naive
   depth test in release is misleading.
2. **`Int` in the language has arbitrary precision.** In the interpreter,
   `9223372036854775807 + 1` is `9223372036854775808`. `i64` is not faithful: generated code
   needs an `i64` fast path with a big-integer fallback, which makes every `Int` operation more
   expensive and a value possibly heap-allocated. The realistic speedup lies between the bare
   `i64` rows (hundreds of times) and the `Rc<Value>` rows (4x to 7x).
3. **A stack overflow in Rust aborts the process** (`SIGABRT`), it is not a catchable panic.
   Matching the interpreter's clean "stack overflow" error needs an explicit depth counter (cheap,
   but extra work per call) or a guard-page signal handler.
4. **The interpreter holds up well on memory:** about 232 bytes per nested call at 1M deep, and
   constant memory for tail calls.

Not tested: building a `String` in a tail accumulator; dropping a deeply nested `Rc` structure
(Rust's drop recurses on the stack, the problem decision 0019 solved with an iterative drop, so
generated code needs the same for recursive types); closures and tail calls through function
values beyond the function-pointer variant; Linux and other architectures (the main thread's stack
and the overflow behavior differ); and the compile time of a large generated program (a tiny file
took 1 to 2 s).

## Reproducing

`variants.rs` is the whole prototype, as a binary that takes `<variant> <n> <stack_mib>`
(`0` for the main thread). Put it in a `cargo` project (`src/main.rs`, no dependencies), build with
`cargo build --release`, and use the two scripts with that binary:

```sh
./maxdepth.sh target/release/rec <variant> <stack_mib> <cap>   # largest n that works
./bench.sh    target/release/rec <variant> <n> <stack_mib> 5    # median time over 5 runs
```

The variant names are the ones in the `match` of the function `go` in `variants.rs`.
