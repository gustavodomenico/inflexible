# 0036. Regular expressions

- Status: accepted; corrected: the help texts of section 9 are the ones the compiler writes,
  and `(?R)` is a flag of a real pattern only; `regex::pattern` cannot be passed as a value
  (`["a+"].map(regex::pattern)` is an error, SPEC 4.7)
- Date: 2027-01-01
- Extends: [0023](0023-pairs-zip-padding-and-weekday-names.md) (the grapheme is the unit of text)
  and [0024](0024-json-and-yaml-resources.md) (a literal checked by the compiler)

## Context

The language has no way to say "two digits, a dash, two digits". A program that reads a date, a
version, a log line or an e-mail-like word today writes a recursion over `string::graphemes`, or
a chain of `split`, `slice` and `toInt` that only works when the separators are fixed. `has`,
`hasPrefix`, `hasSuffix`, `split` and `replace` (SPEC 13.2) all look for a literal text.
CANDIDATES has no entry for this; it is the natural next step after JSON, dates and the command
line.

Regular expressions come with design problems that the rest of the stdlib did not have:

- **The notation is foreign.** It is a language of its own, with its own escapes, and the
  language's rule is "one way to do each thing". The syntax cannot be redesigned here; it can
  only be chosen, limited and checked.
- **Strings fight it.** The only escapes are `\n`, `\t`, `\"`, `\\` and `\{` (SPEC 2.6), there
  are no raw or multi-line strings, and `{` starts an interpolation. Regular expressions use
  `\d`, `\.` and `{2,3}` all the time. What `\d{2,3}` costs today (checked with the compiler):
  `"\d{2,3}"` is an error (`invalid escape sequence \d`), and the text is written
  `"\\d\{2,3}"`. The `}` needs nothing, only the `{`.
- **Units differ.** Text here is counted in graphemes (0023: `length`, `at`, `slice`, and
  searching only matches whole graphemes). Regex engines work in bytes or code points.
- **A pattern can be wrong before the program runs**, exactly like the path of
  `resource::load` (0024), and a wrong pattern should be a compile error with the position
  inside the pattern, not a `Result` nobody can handle.
- **Cost.** The playground runs the interpreter as WebAssembly, so the engine must compile for
  `wasm32-unknown-unknown`, and its size counts (it is measured in section 8).

## Decision

### 1. Representation, naming and the one function that builds a value

- A stdlib module **`regex`** defines one type, **`Regex`** (SPEC 4.1), a record that holds only
  the pattern text, as `Zone` holds only its name:

  ```
  type Regex {
    Regex(source: String)
  }
  ```

  The constructor is private: a `Regex` only exists if its text was checked, so `regex::Regex(...)`
  cannot build one (4.6). `re.source` reads the text. The compiled program is not part of the
  value; the interpreter keeps compiled programs in a cache keyed by the text (section 8).
- **There is one way to build a `Regex`: `regex::pattern(text: String) -> Regex`**, and its
  argument must be a string literal with no interpolation. It is `resource::load` (0024) for
  patterns: the compiler checks the pattern and embeds the `Regex`, so the call cannot fail at
  run time and returns a `Regex`, not a `Result`. A wrong pattern is a compile error pointing
  inside the literal (section 9), and an argument that is not a literal is an error whose help
  says that a pattern is written in the source.
  - The name is not a conversion (3.4). A conversion takes a value and is `toX` or `fromX`; the
    argument of `pattern` is source text, read by the compiler, and the function is not called
    at run time. `resource::load` is the same case: a function named for what it does with what
    is written in the program.
- **Patterns built at run time are out of scope.** A pattern read from a file, typed by a person
  or put together with an interpolation is not written in the source, so it cannot be checked
  when the program is compiled, and it would need a second builder that returns a `Result`
  (`fromString`) and a function that escapes text. The language's rule is one way to do each
  thing, and nearly every pattern of a program is a constant in its source, for which an `Err`
  path would be noise in every caller. Adding a run-time builder later is additive: it is a new
  function that no program depends on. It is an open question, not a feature of this decision.
- A pattern used by several functions is written once in a function with no parameters:
  `fn isoDate() -> Regex { regex::pattern("...") }`. The literal is embedded and compiled once, so
  calling it costs nothing. A constant cannot do this (4.9 stays as it is: a call is an error in
  a constant, `resource::load` included).
- **A pattern that is only fixed text is an error.** `regex::pattern("abc")` is `text.has("abc")`,
  `regex::pattern("\\.")` with `split` is `text.split(".")`: the `string` functions exist for
  literal text, and a second spelling of them is what the language refuses everywhere (a lambda
  that only forwards its arguments, `"{name}"` for `name`, a function that only calls a
  constructor; 0021, 0029). It is the same kind of rule, decided by what the compiler sees: the
  parsed pattern is one literal, with at most `^` or `\A` before it and `$` or `\z` after it.
  The help names the function that does the job: `has`, `split` or `replace` for the text alone,
  `hasPrefix` for `^abc`, `hasSuffix` for `abc$` and `==` for `^abc$`. `(?i)abc`, `\babc\b`,
  `(abc)`, `a{3}` and `ab|c` are patterns, because no `string` function does what they do. The
  empty pattern is fixed text too (`text.isEmpty()`).

### 2. Syntax and engine

- **The syntax is the one of the Rust `regex` crate, version line 1.13 (semver `1`), with its
  parser `regex-syntax` 0.8.** It matches in time proportional to the text times the size of the
  pattern, and has no backreferences and no look-around. This is a feature: a program cannot be
  made to hang by the text it reads, so no timeout exists. It compiles for
  `wasm32-unknown-unknown` (checked, section 8). Its syntax is the common core of Perl-style
  patterns: classes (`[a-z]`, `\d`, `\w`, `\s`, `\p{L}`), groups, alternation, greedy and lazy
  repetition (`*`, `+`, `?`, `{n,m}`, and `*?`), anchors (`^`, `$`, `\b`, `\A`, `\z`).
- **The language does not redesign it.** The notation has equivalent spellings of its own (`\d`,
  `[0-9]`, `[[:digit:]]`; `^` and `\A`). They are text inside a string, in the same way the text
  `json::parse` reads accepts the whitespace RFC 8259 allows; the "one way" rule applies to the
  language around the pattern, not to a foreign notation the compiler only checks. This is the
  one place where this decision keeps two spellings of the same thing, and it is listed again in
  Consequences.
- **Not supported, and a pattern that uses them is a compile error**: backreferences, look-ahead
  and look-behind (the engine's own errors), and **named groups** (`(?P<year>...)`,
  `(?<year>...)`): a group is read by its number (section 4), so a name would be a second way to
  read it. Non-capturing groups `(?:...)` exist and do not take a number. The Unicode properties
  that are not compiled in (section 8) are errors too (`\p{Greek}`).
- **Flags are inline, in the pattern: `(?i)`, `(?m)`, `(?s)`, `(?x)`, `(?R)` and `(?U)`**, in the
  whole pattern or a group (`(?i:abc)`). `(?R)` (CRLF mode, for `^`, `$` and `.` with `(?m)`)
  is only meaningful inside a real pattern: it does not turn fixed text into a pattern, so
  `(?R)abc` is an error like `abc`, while `(?R)a+` is accepted. There are no optional parameters (4.7), so `re.find(text,
  ignoreCase: True)` cannot exist, and a parameter of type `Bool` or a second function for each
  flag (`findIgnoreCase`) would double the API. `(?-u)` turns Unicode off, as in `(?-u:\d)` for
  the digits `0` to `9`; the engine refuses a pattern that could then match part of a character.
- **Unicode is on.** `\d`, `\w`, `\s` and `\b` are Unicode-aware: `\d` matches `٣` too. Where
  only `0` to `9` is meant, write `[0-9]` (`"٣".toInt()` is an `Err`, so a `toInt` after a `\d`
  cannot silently accept them). `(?i)` folds simple Unicode case: `(?i)k` matches the Kelvin sign
  K, and it is not the full case mapping of `string::lowercase`.
- **Anchors and lines.** A pattern is searched in the whole text, anywhere: `find` is not
  anchored, and "the whole text matches" is written `^...$`. `^` and `$` are the start and the
  end of the text; `$` does not match before a final `\n` (unlike Perl and Python), so `^\d+$`
  rejects `"12\n"`. With `(?m)` they are also at each `\n`. `.` does not match `\n` unless
  `(?s)`.
- **Resource limits, fixed and not configurable**:
  - compiled size **1 MiB** (`size_limit(1 << 20)`), where the crate's default is 10 MiB: a
    pattern such as `(a{1000}){1000}` or `\w{100}` is an error ("too large: the compiled
    pattern is over 1 MiB"), not an attempt to allocate gigabytes. Measured: `^(\w+)@(\w+)$` needs
    more than 64 KiB and fits 256 KiB; `(?i)\w{20}` fits 1 MiB; `\w{100}` does not, because a
    Unicode `\w` is large (the help says to use a smaller repetition or an ASCII class);
  - nesting depth of groups **250**, the crate's default;
  - the lazy DFA cache of the crate keeps its default of 2 MiB per compiled pattern (when it is
    full the engine falls back to a slower algorithm, it does not fail).
  - There is no limit on the length of the text, and none is needed for time: matching is
    linear in it.

### 3. Writing patterns in string literals

What a person writes, today and after this decision, is the same: **string literals do not
change**, and there is no second kind of literal.

- `\d{2,3}` is written `"\\d\{2,3}"`: each backslash of the pattern is doubled, and a `{` that
  opens a repetition is written `\{` so that it is not an interpolation. A `}` alone is plain
  text (checked: the lexer accepts `"a}"`). A literal brace in the pattern is `\\\{`, three
  backslashes and a brace, or, shorter and clearer, `[{]`.
- `"` inside a pattern is `\"`, a newline is the escape `\n` of the string (the pattern sees a
  real newline, which it matches as itself), and a tab is `\t`.
- The lexer's help for an invalid escape, today "the valid escapes are \n, \t, \", \\ and \{",
  gains a sentence: "to write a backslash, write `\\`; a regular expression such as `\d` is
  written `\\d`". This is the only change to the lexer.
- **There is no composition.** The argument is one literal with no interpolation, so a pattern
  is not put together from pieces, and a line that exceeds 100 columns because of a pattern
  literal is an error like any string (2.6): a pattern has room for about 85 characters.
  A longer one is several patterns, each checking one part of the text, or it is written with
  `(?x)` only if it still fits. It is not moved to a resource file, because a pattern in a YAML
  file would have to give up the compile-time check, and the file would hold text that cannot be
  read without the code around it.

The three patterns of the task, under this decision and under the best rejected alternative (a
`/.../` literal with no escapes, alternative A below):

| Pattern | This decision | `/.../` literal |
|---|---|---|
| a date `2026-12-30` | `"^(\\d\{4})-(\\d\{2})-(\\d\{2})$"` | `/^(\d{4})-(\d{2})-(\d{2})$/` |
| a version `1.2.3` | `"^(\\d+)\\.(\\d+)\\.(\\d+)$"` | `/^(\d+)\.(\d+)\.(\d+)$/` |
| word `@` word | `"^(\\w+)@(\\w+)$"` | `/^(\w+)@(\w+)$/` |

The doubling adds one character per class, and one more per repetition. It is the price of not
having a second kind of literal, and it is paid only while writing: the compiler reads the
decoded text, and the errors point into the pattern as the reader sees it (section 9).

### 4. API

The module `regex` declares the type `Regex`; the module `regexMatch` declares `RegexMatch`.
A module has one type and that type has the module's name (4.1), so the module of `RegexMatch`
is `regexMatch`. The type cannot be called `Match`: its module would be `match`, a keyword
(2.4). The naming follows `httpRequest` and `processOutput`.

**`regex`**

| Function | Signature |
|---|---|
| `pattern` | `(text: String) -> Regex` (a string literal, checked at compile time) |
| `find` | `(re: Regex, text: String) -> Option(RegexMatch)` (the first match) |
| `findAll` | `(re: Regex, text: String) -> List(RegexMatch)` (the matches, left to right, not overlapping) |
| `replace` | `(re: Regex, text: String, f: fn(RegexMatch) -> String) -> String` (every match, replaced by what `f` returns) |
| `split` | `(re: Regex, text: String) -> List(String)` (the pieces between matches) |

**`regexMatch`**

```
type RegexMatch {
  pub RegexMatch(text: String, start: Int, end: Int, groups: List(Option(String)))
}
```

- `text` is the matched text. `start` and `end` are positions in graphemes in the searched text,
  with an exclusive end, so `text.slice(m.start, m.end)` is `m.text`. `groups` are the capture
  groups: one entry for each `(...)` of the pattern, in the order of the opening parentheses,
  group 0 (the whole match) left out because it is `text`. `Some(s)` when the group took part,
  and **`None` when it did not** (`(a)|(b)` on `b` gives `[None, Some("b")]`, `(\d+)?x` on `x`
  gives `[None]`). A pattern with no groups gives `[]`. A group that is repeated, `(a)+`, has its
  last iteration.
- **The constructor is `pub`** (4.6, rule 13.1-8): every combination of the four fields is a
  valid value, nothing depends on it, and a test builds one to check a function that reads it or
  a replacement function: `test::equal(re.find("x"), Some(regexMatch::RegexMatch(text: "x", start:
  0, end: 1, groups: [])))`. It is the same reasoning as `ProcessOutput` and `HttpResponse`.
- **Groups are read by position only.** The arm of a `match` names them:
  `[Some(year), Some(month), Some(day)] -> ...`. The names in the pattern of the `match` are the
  documentation a named group would have been, and they are typed. The price is that a pattern
  whose groups always take part still has a `Some` for each and a last arm `_ -> ...` that cannot
  happen; the language has no tuples, so there is no shape that says "exactly three strings"
  (alternative F).
- **`replace` takes a function.** `re.replace(text, fn(found) { ... })`: the function receives
  the `RegexMatch` and returns the text that replaces it. There is no `$1` mini-language in a
  replacement (alternative G), so `$` is never special, and a replacement that uses a group
  matches on `found.groups` as any other code. A replacement with a fixed text is
  `re.replace(text, fn(_) { "-" })`. Like `sort`, the function runs natively and nested
  callbacks stop at 200 (0023).
- **No `regex::hasMatch`.** Testing a match is `re.find(text) != None`. `hasMatch` would be
  `find != None`, a function that is a simple combination of others (13.1-7, as `option::isSome`
  and `list::any` were left out). There is no exception to that rule here.
- **No `replaceFirst`, no `split` with a limit, no `findFrom`**: there are no optional
  parameters (4.7), and the first match is `find`, whose `start` and `end` can be passed to
  `slice`.
- `find`, `findAll`, `replace` and `split` are methods of `Regex`: the first parameter has the
  module's type (4.3), the function argument of `replace` is last (13.1-2), and the text is the
  second argument. The `string` module does not mention `Regex`; `text.split(re)` is the
  ordinary type error.
- `find` and `list::find` mean the same thing, the first element that satisfies, and the name is
  kept: one name per concept.

**What overlaps with `string`, and why each stays**

| `string` function | A pattern does the same | Why both |
|---|---|---|
| `has(s, part)` | `re.find(s) != None` | `part` is literal text; a pattern that is only a fixed text is an error (section 1), so the two never spell the same thing |
| `hasPrefix` / `hasSuffix` | `^part`, `part$` | same: an anchored fixed text is an error too, and the help names `hasPrefix` or `hasSuffix` |
| `replace(s, old, new)` | `re.replace(s, f)` | `old` and `new` are literal; with a pattern the replacement is a function. Same name, same concept, different receiver: `s.replace(a, b)` and `re.replace(s, f)` |
| `split(s, separator)` | `re.split(s)` | literal separator against a pattern; same name, same concept |
| `at`, `slice`, `length`, `graphemes` | none | `start` and `end` of a match are positions for `slice` |

Nothing is removed from `string`: literal text is by far the most common search, it needs no
escaping and no compile-time check, and it is the function the error of a fixed-text pattern
points to.

### 5. Positions, graphemes and cost

- `start` and `end` count **graphemes**, like `string::length`, `at` and `slice` (0023), so a
  match can be passed to `slice`. No byte or code point offset is ever shown.
- The engine works on the UTF-8 text, as every engine does, and `.` and `[^a]` match one code
  point. A match is accepted **only if it starts and ends on a grapheme boundary**; this is the
  rule 0023 gave to `has`, `split` and `replace` (`"e"` is not found inside an `é` written as `e`
  and a combining accent). Concretely:
  - the engine finds the leftmost match; if its start or its end is inside a grapheme, it is
    not a match, and the search goes on from the next grapheme boundary after its start;
  - an empty match is only accepted on a boundary, never inside a cluster.
  Consequences, stated so that nobody is surprised: `e` does not match in `"e\u0301"` (a single
  grapheme; the string cannot be written with escapes today, so the text comes from a file or a
  resource), and `^.$` does not match a grapheme that is several code points (`é` written with a
  combining accent, a family emoji): `.` is a code point, and the match would end inside the
  cluster. Text in NFC and ASCII text are never affected. The engine cannot be asked for "a
  shorter match at the same start" when the longest one ends inside a cluster; that shorter
  match is not found. There is no `\X` (a grapheme cluster): the crate does not have it.
- **Cost.** Whether a byte offset is a grapheme boundary is decided locally (the rules of the
  segmentation look at the neighbours, not at the whole text), and the grapheme index of a match
  is counted from the end of the previous accepted match, so `findAll`, `replace` and `split`
  are O(n) in the bytes of the text plus the matching itself, and the result of `replace` is
  built in one pass. `find` counts the graphemes before the match, O(end of the match). A text
  that is ASCII and has no `\r\n` (each byte is a grapheme; one pass over the text, with a fast
  scan) skips all of it: byte offsets are the indices. The one quadratic case is a text that keeps
  producing rejected candidates, each found after scanning far ahead, which needs combining
  marks in the middle of long matches; it is bounded by O(n) per rejected candidate and is left
  as it is.

### 6. Other edges

- **Empty matches** follow the crate, adapted to graphemes: after an empty match the search
  advances one grapheme; an empty match right after a non-empty one is not reported. Checked
  with `a*` on `"baaac"`: `findAll` gives an empty match at 0, `aaa` at 1..4 and an empty match
  at 5; `replace` with `-` gives `-b-c-`; `split` gives `["", "b", "c", ""]`. With a pattern, a
  piece is what is between two matches, and there is one before the first and after the last,
  so `\b` on `"ab cd"` splits into `["", "ab", " ", "cd", ""]`, where `"ab cd".split("")`, a
  literal, splits into the graphemes.
- **Case** is `(?i)`, Unicode simple case folding (section 2). There is no `ignoreCase` function.
- **Equality.** `Regex` is comparable: `==` compares the texts (3.5), as any record. Two patterns
  that accept the same language written differently (`\d` and `[0-9]`) are different values. It
  can be a dictionary key and a set element. `RegexMatch` is comparable structurally.
- **`toString` and interpolation.** `Regex` has no `toString`, so `"{re}"` is the ordinary
  error of a type with none (2.6), and its help says to write `re.source` when the text is meant.
  (A pattern cannot be put inside another by text, since a pattern is a literal with no
  interpolation.)
- **Data type.** `Regex` has no data form, listed with `Set` and `Duration` in the checker's
  refusals: `json::serialize` refuses a value that holds one, with the help to keep the text in
  a `String`, and there is no way to read one back, since a pattern is only built from the
  source. `RegexMatch` holds a `String`, two `Int` and a `List(Option(String))`, so it is a data
  type by the ordinary rule (13.2).
- **Constants and `match`.** A `Regex` cannot be in a constant (4.9), the call to `pattern`
  being a call. A `match` does not match patterns (alternative B): it matches on
  `re.find(text)`.

### 7. Effects

A regular expression is pure. It asks for no capability (4.10): no file, no clock, no network.
`regex` and `regexMatch` are available in tests and in the playground unchanged, and a function
that uses a pattern is a pure function (decision 0027). The cache of compiled programs is
invisible: it changes time, never a result.

### 8. Implementation and cost

- **Declarations.** `crates/inflexible-types/src/stdlib.rs` gains the modules `regex`
  (`function("pattern", 1, "fn(String) -> Regex")`, and the methods `find`, `findAll`, `replace`,
  `split`, with `type Regex` private as `Zone`) and `regexMatch` (`pub` constructors,
  `public_constructors: true`, as `ProcessOutput`), and the list `MODULES` is kept in
  alphabetical order. The interpreter's table has the same modules in the same order, and the
  existing test that compares the two lists keeps passing.
- **The pattern check lives in the types crate**, in a new module `pattern.rs`, because the
  resolver needs it and the interpreter reuses it (`inflexible-eval` already depends on
  `inflexible-types`), so the compile-time and the run-time check are one function:
  `pattern::check(text) -> Result<Compiled, PatternError>`, with `PatternError { message, label,
  help, start, end }` for a range of the pattern in characters. It parses with
  `regex_syntax::ast` and `hir` (nesting 250), whose errors carry a span (unclosed group,
  backreference, look-around, unknown property), walks the syntax tree for a named group (its
  span) and the parsed pattern for the fixed-text rule of section 1, then builds with
  `regex::RegexBuilder::size_limit(1 << 20)` (too large).
- **The compile-time check** is the function `lower_resource_load` of `resolve.rs`, for a second
  native: `is_regex_pattern(id)` next to `is_resource_load(id)`, and a
  `lower_regex_pattern(args, span)` that requires a string literal without interpolation (the
  error is the same as `not_a_literal`, with its own help), calls `pattern::check` and lowers the
  call to the `Regex(source: "...")` value, as `resource_expr` builds the document. The decoded
  text has a table from each character to its place in the source (the five escapes are the only
  difference), read again from the literal's own source text, so the diagnostic span is a
  sub-range of the literal. The type checker needs nothing new: the types are ordinary, except
  that `Regex` is added to the types without a data form.
- **The interpreter**: a module `stdlib/regex.rs` with the natives, and `stdlib/regex_match.rs`
  for the type. A `Regex` is a `Data` with one field, as a `Zone`. A compiled program is looked
  up in a cache keyed by the text, kept by the interpreter's thread and bounded at 32 entries,
  emptied when full (patterns written in the source are compiled at most once each while in
  use, and there are never more distinct texts than literals in the program). A cache entry is at
  most 1 MiB (the size limit) plus a lazy DFA cache of at most 2 MiB, so the bound is 96 MiB in
  the worst case and kilobytes in practice. `replace` calls `f` through `Context`, as `sort`
  does.
- **Dependencies.** `regex` and `regex-syntax` in `inflexible-types` (and nothing new in
  `inflexible-eval`, which reaches the compiled pattern through `pattern`). The version is
  `regex = "1.13"` with `default-features = false` and `features = ["std", "unicode-perl",
  "unicode-case", "unicode-gencat"]` in every target, which decides the classes (`\d \w \s \b`,
  `(?i)`, `\p{L}` `\p{Lu}` `\p{Nd}`...) identically in the CLI and the playground, and
  `[target.'cfg(not(target_family = "wasm"))'.dependencies] regex = { features = ["perf"] }`
  for the native builds only, as `jiff` and `ureq` are handled: `perf` (lazy DFA, literal
  optimizations) changes speed, never a result. `unicode-script`, `unicode-age`, `unicode-bool`
  and `unicode-segment` are off, and `\p{Greek}` is an error. `regex-syntax` 0.8 has the same
  Unicode features. The lockfile gains `regex`, `regex-automata`, `regex-syntax`,
  `aho-corasick` and `memchr` (the last two only in native builds).
- **WebAssembly size, measured before the implementation.** A copy of the repository in `/tmp`
  was built with `cargo build -p inflexible-wasm --target wasm32-unknown-unknown --profile wasm`
  (the profile of `scripts/build-wasm.sh`, `opt-level = "s"`, LTO), once as it is and once with
  `regex` with the features above (no `perf`) used by `find`, `captures`, `split` and
  `replace_all`, so that nothing is removed as dead code:

  | | Raw `.wasm` | `gzip -9` |
  |---|---|---|
  | as it is today | 1,907,995 bytes | 618,433 bytes |
  | with `regex` | 2,317,045 bytes | 761,571 bytes |
  | difference | +409,050 (+21%) | +143,138 (+23%) |

  `wasm-bindgen` then makes the file slightly smaller (the file in the playground today is
  1,775,926 bytes). For choosing the features, a bare module that only calls the crate was also
  built: all the defaults (`std`, `unicode`, `perf`) +940 KB, `unicode` without `perf` +632 KB,
  the features above +458 KB, with `perf` +766 KB. So `perf` (about 300 KB) and the scripts,
  ages and boolean properties (about 170 KB) are what is left out of the playground. The
  native binary's size and the speed of the WebAssembly build without `perf` were not
  measured (the matching stays linear; only a constant changes).
- **WebAssembly size, measured after the implementation.** The file that `wasm-bindgen` writes for
  the playground went from 1,775,926 to 2,223,753 bytes (+447,827, +25%), and from 610,240 to
  768,609 bytes with `gzip -9` (+158,369, +26%). The file before was built a few hours earlier
  from a tree that did not have the other changes of the same day, so the difference is an upper
  bound for `regex`, its parser and the natives.
- **Tests.** Unit tests in `pattern.rs`: valid patterns, each error kind with its position
  (unclosed group, class, repetition, backreference, look-around, named group, unknown
  property, pattern that is one fixed text with and without anchors, too large, too deeply
  nested). Tests of the natives in `regex.rs`: `find`, `findAll`, `replace`, `split`, groups
  that did not take part, a group in a repetition, empty matches (`a*`, `\b`, `(?m)^`), `$`
  before a final newline, `(?i)`, `\d` on `٣`, positions in graphemes with combining accents and
  a family emoji, a match rejected inside a cluster, the ASCII fast path against the general path
  on the same texts (same results), a long text for the cost, and the cache at its bound. The
  existing test that `MODULES` of the two crates agree. Resolver fixtures: a wrong literal with
  its span through the escapes, a non-literal, an interpolation, and `pattern` in a constant (the
  usual error). A formatter test that a file with patterns is canonical. CLI end-to-end: a
  program that uses `regex`, and a program with a compile error in a pattern that prints the
  diagnostic of section 9. WebAssembly: the same program gives the same output there, and the
  exercises that use patterns run through `inflexible-wasm`.

### 9. Formatting, errors and the playground

- **Formatting is unaffected.** There is no new syntax, no new token and no new rule in SPEC
  section 8.
- **The error for a wrong literal** (the compiler prints this, with the caret under the
  character the engine points at, after the escapes are decoded):

  ```
  error: `^(\d{4})-(\d{2}$` is not a valid pattern
    ┌─ version.ifx:7:39
    │
  7 │   let re = regex::pattern("^(\\d\{4})-(\\d\{2}$")
    │                                       ^ this group is never closed
    │
    = help: add the missing `)`

  found 1 error in 1 file
  ```

  Other errors, with the same shape: `` `(a)\1` is not a valid pattern `` with the label "a
  backreference" and the help "this engine has no backreferences or look-around, so that
  matching takes time proportional to the text; to compare two parts of a text, find them with
  groups and compare the strings"; `` `(?<year>a)` has a named group `(?<year>` `` with the label
  "groups are read by position" and the help "write `(...)` and name the parts in the `match`,
  as in `[Some(year), Some(month)] -> ...`"; a fixed-text pattern (`abc`) with the label "this is only fixed text"
  and the help "a pattern that is only fixed text is `text.has("abc")`, or `text.split("abc")`
  and `text.replace("abc", ...)`; the `string` functions do that, and a pattern is for what
  they cannot say" (the function follows the anchors: `hasPrefix` for `^abc`, `hasSuffix` for
  `abc$`, `text == "abc"` for `^abc$`, `text.isEmpty()` for an empty pattern); a pattern over
  the size limit with the label "too large: the compiled pattern is over 1 MiB" and the help
  "use a smaller repetition count or an ASCII class such as `[A-Za-z0-9_]` in place of `\w`". A non-literal
  is `` `regex::pattern` takes a string literal ``, label "not a literal pattern", help "the
  compiler checks the pattern, so it is written in the source: `regex::pattern(\"^\\\\d+$\")`".
  `regex::pattern` as a value (`["a+"].map(regex::pattern)`) is an error too: "`regex::pattern`
  takes a string literal that the compiler checks, so it cannot be passed as a value", with the
  help to call it with a literal (SPEC 4.7).
- **The playground**: completions for `regex` (the function `pattern` and the methods `find`,
  `findAll`, `replace`, `split` after `re.`), the module `regexMatch` and the types `Regex` and
  `RegexMatch`. The errors are the compiler's, so a wrong pattern is a live error at the position
  inside the pattern.
- **Examples** (names and what they teach): a category *Text patterns* with `readingParts`
  (`pattern`, `find`, groups read in a `match`, a function with no parameters that names a
  pattern, the `None` for a group that did not take part), `replacingWithAFunction` (`findAll`
  and `replace` with a function) and `splittingText` (`split`).
- **Exercises**: `extractTheNumbers` (`findAll` and `toInt`, the first use of a pattern) and
  `readALogLine` (groups into a record, and the `Err` when the line does not fit).

Realistic code in the current syntax, checked with the implementation:

```
// version.ifx
pub type Version {
  Version(major: Int, minor: Int, patch: Int)
}

pub fn fromString(text: String) -> Result(Version, String) {
  let re = regex::pattern("^(\\d+)\\.(\\d+)\\.(\\d+)$")
  match re.find(text) {
    Some(found) -> versionOf(found.groups)
    None -> Err("`{text}` is not a version such as 1.2.3")
  }
}

fn versionOf(groups: List(Option(String))) -> Result(Version, String) {
  match groups {
    [Some(major), Some(minor), Some(patch)] -> build(major, minor, patch)
    _ -> Err("a version has three numbers")
  }
}

fn build(major: String, minor: String, patch: String) -> Result(Version, String) {
  Ok(Version(major: major.toInt()?, minor: minor.toInt()?, patch: patch.toInt()?))
}
```

```
// text.ifx
fn isoDate() -> Regex {
  regex::pattern("^(\\d\{4})-(\\d\{2})-(\\d\{2})$")
}

fn hideDomains(text: String) -> String {
  let re = regex::pattern("(\\w+)@(\\w+)")
  re.replace(text, fn(found) {
    match found.groups {
      [Some(user), Some(_)] -> "{user}@***"
      _ -> found.text
    }
  })
}

fn versions(text: String) -> List(String) {
  let re = regex::pattern("\\d+\\.\\d+\\.\\d+")
  re.findAll(text).map(fn(found) { found.text })
}

fn fields(line: String) -> List(String) {
  let re = regex::pattern("\\s*,\\s*")
  re.split(line)
}
```

For the version, a fixed separator is also `text.split(".")` and `toInt`, which is shorter and
stays the better way when the shape is that simple; the pattern is for checking that the text
has the shape at all.

## Alternatives considered

- **A. A regex literal, `/^\d{4}-\d{2}-\d{2}$/`.** It is the only option that removes the
  doubled backslashes (table in section 3), and it is the best rejected alternative. It is a
  second kind of literal: a token that does not exist today, the ambiguity with the `/`
  operator for a lexer that reads left to right (a `/` after a value is a division, after an
  operator a pattern), an escape for `/` inside, and no interpolation. The formatter, the
  highlighter, the grammar (SPEC 10) and the playground would learn it. A variant that keeps one
  kind of literal and reads the argument of `regex::pattern` raw (no escapes, no interpolation)
  makes the lexer depend on the callee and gives the same result with the same problems, plus
  the impossibility of writing `"` inside. Rejected: the doubling is noise, but noise of one
  character, in one place, and the language does not grow.
- **B. A `match` that matches patterns** (`match text { "^(\\d+)$" as n -> ... }`). It would
  bind groups with types and is attractive. Rejected: a new kind of pattern in 5.4, whose
  exhaustiveness and reachability (0020) would need the inclusion of languages of regular
  expressions; a second way to test a match next to `find`; and the bindings would need the
  same `Option` of each group, with no better shape, since there are no tuples.
- **C. No regular expressions: string functions and recursion.** It is what exists. A date
  written by hand is a recursion over graphemes or a `split` chain with a conversion at each
  step, with errors reported in the wrong words. That works for a fixed separator (and it stays
  the recommended way there), and it does not scale to alternatives, repetition and classes.
  Rejected.
- **D. A builder or combinator library** (`regex::digit().repeat(4, 4)...`). The types say what
  is wrong, and the notation is gone. Rejected: a date takes ten lines, everybody knows the
  text notation and its documentation, and the engine would still need a notation of its own to
  interpret.
- **E. A grapheme-based engine**, where `.` is a grapheme and matches never fall inside one.
  Conceptually the cleanest, and the one consistent with 0023. Rejected: there is no such engine
  to use; writing one means a parser, the Unicode tables and linear-time matching that are
  already in `regex`, and classes such as `\p{L}` would need a definition for clusters. The
  boundary rule of section 5 gives the same answers for every text that is not built from
  combining marks.
- **F. Named groups with a `Dict`** (`m.named.get("year")`). Two ways to read the same group
  (a named group is also numbered), or a group that is in one and not in the other. The
  `Dict(String, String)` with only the groups that took part has one `Option`, but the names
  are not checked against the pattern. Rejected for now, and may be revisited (Open questions).
  `groups: List(String)` with `""` for a group that did not take part was also rejected: a group
  that matched the empty text cannot be told from one that did not take part.
- **G. The `$1` replacement mini-language** (`re.replace(text, "$2/$1")`). A second language
  inside a string, with its own escape (`$$`), an ambiguity (`$1a` against `${1}a`), and a
  failure at run time for a group that does not exist. The function is more general and is
  checked by the type checker. The cost is length: `re.replace(text, "<$0>")` is
  `re.replace(text, fn(found) { "<{found.text}>" })`. Rejected.
- **H. Flags as arguments** (`ignoreCase: True`, a record of options, `findIgnoreCase`). Not
  possible without optional parameters (4.7); as a record or a `Bool` parameter on each
  function it is a flag that every call must spell out, and the inline `(?i)` would still be in
  the notation. Rejected.
- **I. `regex::hasMatch(re, text)`.** It is `find != None`, which rule 13.1-7 leaves out
  (`option::isSome`, `list::any`). Rejected, with no exception.
- **J. Patterns in `resources/*.yaml`.** A YAML single-quoted scalar has no escapes, so `\d{4}`
  would be written as is. Rejected as the way to write patterns: a short pattern would need a
  file, a name and a load (and a way to read a `Resource` into a `Regex` at compile time, which
  `fromResource` does not do), and the `regex::pattern` check already covers a pattern in its
  place. Long texts of the program stay in resources (2.6), and a pattern is not a long text.
- **K. The `regex` crate with all defaults, or `fancy-regex` for backreferences and look-around.**
  The defaults cost +940 KB for a bare module against +458 KB (section 8). `fancy-regex`
  backtracks: a pattern could run for an exponential time on a text, and the interpreter has no
  timeouts; look-around and backreferences are rarely missed by what the language is for.
  Rejected.
- **L. A `Regex` that is a data type, or that has a `toString`.** A data type would need `decode`
  to build a pattern from a document, and the compile-time check would be bypassed; a `toString`
  would make `"{re}"` a way to compose patterns by text, which changes their meaning (`a|b`
  inside `x{re}`). Rejected; `source` is a field.
- **M. Two builders, one for a literal and one for text built at run time** (`regex::pattern` and
  `regex::fromString` returning a `Result`, with `regex::escape`), the argument deciding which
  one is allowed. It was the first form of this decision. Rejected by the rule of one way:
  two functions that build the same value, a rule that sends each call to one of them, and an
  `escape` function to feed the second, for a need (a pattern that is not in the source) that no
  example or exercise has. It can come back as an additive decision if the need shows.
- **N. Allowing a pattern that is only fixed text.** `regex::pattern("abc")` would work, and
  `^abc` for `hasPrefix`. Rejected: it is a second spelling of the `string` functions, for no
  gain, and the error teaches the right function.

## Consequences

- The language gains validation and extraction of text by shape, with one function that builds a
  pattern and no new syntax.
- A wrong pattern never reaches a run, and none in the test suite or the playground behaves
  differently from the CLI (the Unicode classes are the same in every build).
- The playground grows by about 150 KB compressed (+158 KB measured): the largest single addition to the
  WebAssembly module so far. It is the price of the engine's Unicode tables and matching code.
- Programs pay one backslash more in each class.
- A pattern cannot be put together from pieces or read at run time, and it fits in a line of
  100 columns. What needs more is several patterns or, if it turns out to matter, a later
  decision (Open questions).
- A `match` on the `groups` of a match has a last arm that cannot happen when the pattern is
  fixed. That is the honest price of "no tuples".
- Patterns that need look-around or backreferences are not expressible; the answer is `find`
  and a comparison of strings, or a recursion.
- No function shows a byte or a code point offset: positions are graphemes everywhere.
- A `regex` in a constant is not possible, so a name for a pattern is a function with no
  parameters. The literal is embedded, so it is compiled once.
- The one place with two spellings of one thing is inside the pattern text: `\d`, `[0-9]` and
  `[[:digit:]]`, `^` and `\A`. It belongs to the foreign notation, not to the language around
  it, and the compiler cannot choose between them without redefining the notation.

## What changes

- **SPEC.** 9 (a row for each of: a regex literal, named groups, `$1` in a replacement, flags as
  arguments, `text.split(re)`, `hasMatch`, a pattern built at run time, with what to use);
  13.2 (the modules `regex` and `regexMatch` with their tables, the limits, the notation, and
  the note for the playground); 2.6 (the sentence about `\\` in the help of the lexer, and a
  mention that a pattern is written with doubled backslashes); 13.1 unchanged. The README
  index and the ROADMAP (a line for the milestone).
- **Stdlib declarations** (`stdlib.rs`): the modules `regex` and `regexMatch` and the types
  `Regex` and `RegexMatch`.
- **Type checker and resolver** (`inflexible-types`): `pattern.rs` (the check and the messages),
  `lower_regex_pattern` in `resolve.rs`, the map from decoded text to source positions, the
  help of the lexer's invalid escape, and `Regex` among the types without a data form.
- **Interpreter** (`inflexible-eval`): `stdlib/regex.rs` and `stdlib/regex_match.rs`, the
  cache of compiled programs, the grapheme rule and the conversion of offsets.
- **WebAssembly and playground**: the dependency and features above, no other code; completions.
- **Examples and exercises**: the category *Text patterns* with three examples, and the
  exercises `extractTheNumbers` and `readALogLine`, each with `description.html` or statement,
  expected output and tests.
- **Tests**: as listed in section 8.
- **Dependencies**: `regex` and `regex-syntax` in `inflexible-types`, with the features above.

## Open questions

- **A pattern built at run time.** Not part of this decision (section 1). If a program needs to
  read a pattern from a file, or to search for text typed by a person, the candidate is a
  function that returns a `Result(Regex, String)` and one that escapes text so that it can be
  searched for inside a pattern. It is additive, and must come with the reason why one way is
  not enough.
- **Composing a long pattern.** Without interpolation a pattern is at most one line. If real
  patterns turn out to be longer, the candidate is to accept constants that are literals,
  interpolated, as the argument (4.9 already lets a constant interpolate constants), still
  checked at compile time.
- **Named groups.** Refused so that a group has one way to be read. If patterns with more than
  four groups turn out to be common in the examples, a `Dict(String, String)` field of the match
  (named groups that took part) is the candidate, and the numbered list would then have to omit
  them; that would be a new decision.
- **The limits.** 1 MiB of compiled size and a cache of 32 programs are chosen from a few
  measured patterns, not from a corpus. The error for `\w{100}` is the most likely complaint.
- **The boundary rule for a shorter match.** A match whose end falls inside a cluster is dropped
  without trying a shorter one at the same start. It matters only for text with combining marks
  in the middle of matches. If a real case shows up, the alternative is to widen such a match to
  the whole cluster, at the cost of 0023's rule.
- **Size of the playground.** If the playground's load time matters more, the module can be
  loaded only when a program uses `regex`, which is a change to the playground's loader and not
  to this decision.
- **ASCII classes.** `\d` matching `٣` is the crate's default and the common notation; the help
  could mention `[0-9]` when a pattern with `\d` is followed by a conversion. Not decided.
