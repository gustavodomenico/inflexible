# 0023. Pairs, `zip`, `indexed`, `takeWhile`/`dropWhile`, padding and weekday names

- Status: accepted; replaced in part by [0029](0029-leaner-syntax.md) (`pair::new` is gone: the
  constructors of `Pair`, and of `Entry` and `Weekday`, are `pub`); the limits of padding and
  of `list::range` are fixed (SPEC 7.3)
- Date: 2026-12-31

## Context

A few common tasks had no stdlib function, so every program wrote them by hand, each in its own
way:

- printing a list with positions needed a recursive function that carried a counter, or
  `list::range` with `at`, whose `None` arm can never happen;
- walking two lists side by side needed a recursion over both;
- "the elements while a condition holds" (a sorted list cut at a threshold) needed a recursion,
  since `filter` does not stop at the first failure;
- aligning a column of numbers needed a `match` on the length of the text;
- printing the day of the week needed a seven-arm `match` that only repeated the constructor
  names.

None of these is a simple combination of existing functions (SPEC 13.1, rule 7): the only
general way to write them is recursion, and there is no tuple type to return two values at once
(SPEC 9).

## Decision

- **A `pair` module** with `type Pair(A, B) { Pair(first: A, second: B) }` and
  `pair::new(first, second)`, built like `entry` (SPEC 4.6: outside the module a pair is only
  built with `new`; its fields are read and matched anywhere). `Entry` stays for `dict`: its field
  names say what a dictionary holds, and a pair in general has no key.
- **`list::zip(xs, ys) -> List(Pair(T, U))`** stops at the end of the shorter list, as in most
  languages; a mismatch in length is normal data (a header and its rows), not a failure, so it
  needs no `Result`.
- **`list::indexed(xs) -> List(Pair(Int, T))`** counts from 0, like `at`, `slice` and `update`.
  It is the one way to get an index next to each element.
- **`list::takeWhile(xs, f)` and `list::dropWhile(xs, f)`** split the list at the first element
  for which `f` is `False`. `f` is not called past it. They are not `filter`: elements after the
  first failure are never kept by `takeWhile`, even when they would pass.
- **`string::padStart(s, length, fill)` and `string::padEnd(s, length, fill)`** add `fill` until
  `s` has `length` graphemes, like the rest of `string` (SPEC 2.6). The cases that could be
  errors are all given a meaning instead, so the functions return `String`, not `Result`:
  - `s` already has `length` graphemes or more (a negative `length` included): `s` unchanged.
    Padding never cuts text; cutting is `slice`.
  - `fill` has several graphemes: it repeats and is cut to the graphemes missing, from its start,
    on both sides: `"7".padStart(4, "ab")` is `aba7` and `"7".padEnd(4, "ab")` is `7aba`.
  - `fill` is empty: `s` unchanged, the same as `replace` with an empty `old`.
  - Padding of more than 268,435,456 bytes (256 MiB) is the "out of memory" fatal error, as a
    range of more than 10,000,000 numbers is for `list::range`: both are fixed limits, checked
    before anything is built (SPEC 7.3). (This replaces "too large to fit in memory", which
    left the limit to the machine.)
  The fill has no default (SPEC 9: no default parameters), so the space is always written.
- **`weekday::toString(w) -> String`** gives the name of the constructor, `Monday` to `Sunday`.
  It is the `toString` conversion of rule 3.4, a method of the source type. It is not localized:
  localized names wait for the open question on localization (decision 0017, ROADMAP).
- **`takeWhile` and `dropWhile` stay native**, like `sort`, and are not added to the functions
  the machine runs past 8 nested callbacks (decision 0019). The machine runs `map`, `fold` and the
  others because programs recurse through them (`children.map(depth)`); a predicate that recurses
  back into the same `takeWhile` is rare, and their callbacks are usually one-level expressions
  (`fn(x) { x < limit }`) that need no machine anyway. Native callbacks stay limited to 200 nested
  ones, as for `sort`.

## Alternatives considered

- **An inclusive range** (`list::rangeInclusive`, `a..=b`): left out. It is `list::range(a, b + 1)`,
  a simple combination (rule 7), and two range functions would make every loop a choice.
- **An instant shown in local time** (`instant::toLocalString(zone)`): left out. It is
  `i.toDate(zone)` and `i.toTime(zone)`, and a name made of `to` and a capital letter is a
  conversion whose target is a type (SPEC 3.4): `LocalString` is not one.
- **Tuples instead of `Pair`**: a new kind of type with its own syntax (`(a, b)`, `.0`), patterns
  and formatting rules, for what one stdlib record does. Two ways to group values would break the
  core rule.
- **`zip` failing on lists of different lengths** (`Result`): every caller would have to handle an
  error that usually does not matter; the length is easy to compare first when it does.
- **`indexed` counting from 1**: friendlier for printing, but every other position in the stdlib
  counts from 0, and the `+ 1` when printing is visible in the code.
- **A fill of one grapheme only, or a fatal error for an empty fill**: a fill such as `"-="` is
  useful for separators, and an error for an empty fill would make `padStart` the only `string`
  function that fails on an empty argument.
- **Padding that cuts long text** to exactly `length`: silently losing data in a table is worse
  than a column that does not line up; `slice` cuts when that is wanted.
- **Running `takeWhile` and `dropWhile` in the machine**: possible, as `Loop` variants, but it adds
  code to the interpreter for a recursion pattern that is rare (the same reasoning as for `sort`).

## Consequences

- `Pair` and `pair` become stdlib names: a project type cannot be called `Pair` and a project
  module cannot be called `pair.ifx`.
- `list` gains four methods, `string` two and `weekday` its first one; the playground's
  completion lists them.
- The examples use them: `loopsTranslated/indexAndValue` uses `indexed`,
  `loopsTranslated/nestedLoops` uses `padStart`, `datesAndTimes/calendarDates` prints the day's
  name, and `dataStructures/pairs` shows all of them.
- A predicate passed to `takeWhile` or `dropWhile` that recurses through them more than 200 levels
  deep ends with "stack overflow", like a comparison function of `sort`.
