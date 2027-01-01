# 0020. Exhaustiveness and reachability of `match`

- Status: accepted; replaced in part by [0028](0028-stdlib-without-imports.md) (missing cases
  are written without a module prefix in every module)
- Date: 2026-12-31

## Context

0003 makes `match` the only branching construct and requires it to be exhaustive, and SPEC 5.3
says so, but until now nothing checked it: a `match` that missed a case compiled, and the
interpreter stopped the program with an `internal` fatal error when no arm matched (0014, 0018).
That was the one internal error a program could reach. An arm that can never match (a repeated
arm, an arm after `_`) went unnoticed too, although 0008 rules out dead code.

The type checker of 0018 now records the type of every expression and checks every pattern
against its subject, so the information needed is available at compile time. The playground
checks on every keystroke (250 ms after the last one), and a whole example takes about a
millisecond to check, so the check must stay cheap even for unusual matches.

## Decision

- **A `match` that does not cover every value of its subjects is a compile error.** The message
  names the missing cases as patterns the user could write in that module: `None`,
  `Some(Err(_))`, `[_, _, .._]`, `Rect(width: _, height: _)` inside the type's module and
  `shape::Rect(width: _, height: _)` outside it, `None, False` for several subjects. It shows up
  to 3, most general first (fewest constructors), then "and N more". A single missing case gets
  the help "add an arm `case -> ...`"; several get "add an arm for each missing case, or a last
  arm `_ -> ...`". When the only missing values are those no literal names (`Int` and `String`
  have too many values to list), the message is "this `match` does not cover every `Int`" and the
  help asks for a last arm `_` (or a name).
- **An arm that can never match is a compile error**: "this arm can never match: earlier arms
  cover every value it matches", with a secondary label at an earlier arm that alone covers it,
  when there is one (an arm after `_`, a repeated arm). Two arms together covering a third
  (`True`, `False`, `_`) get no secondary label.
- **Algorithm: Maranget's usefulness** ("Warnings for pattern matching", 2007) over a matrix
  with one row per arm and one column per subject. An arm is unreachable when its row is not
  useful after the rows above it; the `match` is exhaustive when a row of wildcards is not
  useful after all of them, and the values that make it useful are the missing cases. It
  handles multiple subjects, nested patterns and constructor fields directly.
- **Constructors come from the patterns.** Patterns were already checked against their subjects,
  so the first constructor pattern in a column names the column's type, and a column of only
  wildcards is covered whatever its type. The subject types of 0018 are used to skip a `match`
  with type errors and to name the type in "does not cover every `Int`"; nothing is inferred
  again.
  - Sum types (prelude, stdlib, project types, with or without type arguments) and records: the
    constructors of the declaration, a finite set.
  - `Int` and `String`: literals, a set that is never complete, so only `_` or a name covers it.
  - `List(T)`: by length. With `E` the length of the longest exact pattern (`[a, b]`) and `R`
    the length of the longest prefix of a rest pattern (`[a, .._]`) in the column, each length
    below `L = max(E + 1, R)` is a constructor ("exactly n elements"), and "at least `L`
    elements" is the last one: every longer list matches the same patterns as a list of length
    `L`.
- **The default matrix instead of expanding.** When the patterns of a column do not mention
  every constructor of its type, the rows that start with a wildcard decide, once, for all the
  constructors not mentioned: a type with many constructors is not expanded when few appear.
  Missing cases are enumerated with the constructors not mentioned first (they give the most
  general cases) and cut at 50, so the "and N more" count is exact up to 50 and "and more" past
  it. Every step spends fuel (100,000 per `match`); a pathological `match` that runs out is not
  reported rather than slowing the checker down.
- **No cascades.** A `match` is only checked when its subjects and patterns have no errors (an
  unknown constructor, a pattern of the wrong type, a wrong number of patterns) and the subject
  types hold no error type. Errors in the arm bodies do not stop the check.
- **When.** Each `match` is recorded while its function (or constant) is checked and analysed at
  the end of the top-level declaration, when the types of its subjects are known.
- **Run time.** The interpreter keeps its "no arm of this `match` matches" check as a safety net,
  marked `internal`: a program that compiles cannot reach it. The CLI and the playground show
  internal errors with a note saying they are a bug in inflexible. SPEC 7.3 says that a `match`
  without an arm for a value is not a fatal error but a compile error.

## Alternatives considered

- **Expanding every constructor** at every column (the textbook version of usefulness): simple,
  but exponential in the number of subjects for wide matches, and it lists every constructor of
  a large stdlib type (`Weekday`, `Month`) separately. The default matrix keeps common matches
  linear.
- **Inferring the constructors from the subject types** instead of the patterns: more work for
  the same answer, since a pattern already fixes its type; the types are only needed to report.
- **Space-based checking** (subtracting the space of each pattern from the type's space, as in
  Scala): needs a representation of sets of values per type and is harder to bound. Usefulness
  answers both questions (missing cases and unreachable arms) with one function.
- **Ranges for `Int` literals** (`..=-1`, `1..=9`, as Rust reports them): the language has no
  range patterns, so a missing case could not be written; `_` is the only answer the user can
  write, and the message says so.
- **Warnings for unreachable arms**: 0008 rules out warnings; an arm that never runs is dead
  code, so it is an error.
- **Reporting every missing case**: unreadable for wide matches (10 subjects of `Weekday` miss
  millions of combinations). Three most general cases and a count are enough to see what to add.

## Consequences

- The `internal` fatal error for a `match` disappears from reachable programs; every fatal error
  a compiled program can hit is one of those listed in SPEC 7.3 (which has grown since: the
  list is there, not counted here).
- A `match` on `Int` or `String` must end with `_` or a name, even when the program only ever
  passes the listed values.
- Missing cases inside `Int` or `String` positions are written `_` (`Some(_)` for
  `Some(0)` and `None`), which covers values that are already handled; the user adds the arm
  after the existing ones.
- A missing constructor of a module the current one does not import is still written with its
  prefix; adding that arm then needs the `import` (and the checker says so).
- Checking the largest example in the playground stays under a millisecond. The reachability
  check is quadratic in the number of arms (each arm is compared with the ones above it): a
  file with a single `match` of 500 `Int` literals takes about 6 ms to check in WebAssembly,
  one of 1,000 literals about 18 ms. Real matches have tens of arms at most.
- A `match` that exhausts the fuel is accepted without a report; the safety net at run time
  still stops a program that reaches a missing case there.
