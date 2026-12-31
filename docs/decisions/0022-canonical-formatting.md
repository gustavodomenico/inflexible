# 0022. Canonical formatting checked at compile time, and `inflexible fmt`

- Status: accepted
- Date: 2026-12-31

## Context

The SPEC says that code that is not in canonical form does not compile (SPEC 1, decision 0008),
and section 8 listed a few rules: 2-space indentation, 100 columns, braces on the line of the
declaration, spaces around operators, blank lines, trailing commas. Nothing checked them, there
was no `inflexible fmt`, and section 8 left most of the layout open: where a long line breaks,
which blocks may be on one line, what happens to comments, and how blank lines inside a function
are counted ("at most one", which is a choice left to the author).

The lexer already leaves tabs and carriage returns to this check and does not count columns, so
the format check reports them without duplicating a lexical error. The playground checks every
file of an example on each keystroke, in about 0.3 ms per example in WebAssembly, so the check
must cost about as much as a walk of the tree.

## Decision

- **The layout is a function of the program alone.** The formatter builds the canonical text from
  the syntax tree and the comment tokens. It ignores the original spaces, indentation, line
  breaks, blank lines and trailing commas, except one thing: whether a blank line follows a
  top-level comment, which decides whether the comment documents the declaration below it
  (SPEC 2.2). Two files that differ only in layout format to the same text, and a test rewrites
  every example and fixture with random layout to check it.
- **Where it lives.** A `format` module of `inflexible-syntax`, not a new crate: it needs only the
  tokens, the tree and the source, and its three users (the type checker's loader, the CLI and
  the WebAssembly crate) already depend on that crate. It has three parts:
  - `layout` turns the tree into a document of text, possible line breaks, groups and
    alternatives, and places the comments;
  - `doc` prints the document at 100 columns with the algorithm of Wadler's "prettier printer",
    in the variant Prettier uses: a group is flat when everything up to the next possible line
    break after it fits; otherwise its breaks are taken and the groups inside decide again. An
    alternative tries layouts in order and keeps the first whose first line fits, which is how a
    call keeps a trailing lambda on its line;
  - `diff` compares a file with its canonical text and explains the differences.
- **Rules decided where SPEC 8 was silent or ambiguous** (SPEC 8 now states them all):
  - *No blank line inside a declaration.* The SPEC allowed "at most one" inside functions, which
    leaves a choice to the author. A function that needs paragraphs can be split, or use a
    comment.
  - *Imports are packed*, one per line with no blank line between them (as every example does);
    every other declaration, constants included, is separated by exactly one blank line.
  - *Function bodies are always on their own lines*, as in every example; *lambda bodies are on
    one line* when they are a single expression that fits; `match` arms and arm blocks are always
    on their own lines (the grammar requires it).
  - *Lists break one item per line with a trailing comma*, deciding from left to right. A list is
    the arguments of a call, parameters, constructor fields (declared or given), list items and
    pattern fields and items.
  - *The last argument of a call* stays on the line of the `(` when it is a lambda or a list and
    the other arguments fit: `xs.each(fn(x) {` and `dict::fromList([` break the lambda's body or
    the list, not the arguments.
  - *Some things never break*: a line break between two operands, or before a `.`, would end the
    line inside a block (newlines separate lines there, SPEC 2.1), so operators and method chains
    never break anywhere; type expressions, type parameters, lambda parameters and the value of
    `Some(`, `Ok(` and `Err(` have no trailing comma in the grammar, so they do not break either;
    `match` subjects and the patterns of an arm are outside any parentheses. A line that is still
    longer than 100 columns in canonical form is an error that tells the author to name part of
    it with `let`, as SPEC 2.6 already said for strings.
  - *A column is one Unicode character*, as in the columns of error messages.
  - *Comments* are written `// text`. They are placed by position: before an item of a sequence
    (declarations, lines of a block, arms, constructors, list items) or at its end before the
    closing delimiter. A comment anywhere else (between an operator and its operand, inside a
    type) is an error, so the formatter never drops or moves a comment into a different
    construct. A top-level comment block keeps whether it touches the declaration below.
  - *Documentation does not depend on indentation.* The parser used to count only comment lines
    in column 1 as documentation; since the formatter moves top-level comments to column 1, an
    indented comment line directly above a declaration would have become documentation. Now
    every comment line directly above counts, so formatting never changes the tree.
  - A tab inside a string is written `\t`, since files have no tabs.
- **The check runs at compile time**, in the loader of `inflexible-types`, right after a file is
  parsed, so `check`, `run`, `test` and the playground's live errors report it from the same
  code. It runs only on files without lexical or syntax errors (the formatter refuses those: it
  never guesses what a broken program means), and its errors come after the other errors of their
  file, unsorted with them: one run shows everything, and what the program means is read first.
- **Errors.** The file and its canonical text are compared line by line (a patience diff: lines
  that occur once on each side anchor the comparison, so a declaration matches itself rather
  than some blank line, and Myers' algorithm compares the lines between anchors). Each run of
  differing lines is split where the code on both sides is the same apart from spaces and
  commas, and where a blank line is missing or extra, so each difference covers one change, and
  a run of as many lines on both sides is reported line by line. A difference is
  described by what changed: "expected 2 spaces of indentation", "tabs are not allowed", "a space
  is expected here" (pointing at the column), "a blank line is expected between declarations",
  "blank lines are not allowed inside a declaration", "a list on one line has no trailing comma",
  "this fits on one line", "this spans 3 lines in canonical form", "this line is 112 columns long;
  the limit is 100", "lines end with `\r\n`", "the file must end with a line break". The help
  shows the canonical lines when there are few and ends with "run `inflexible fmt` to format the
  file", which the playground uses to offer its quick fix. Three differences are reported per
  file at most; the third says how many more there are. Lines still too long in canonical form
  get their own error, whose help does not mention `fmt`, since it cannot fix them.
- **`inflexible fmt [--check] [path]`** rewrites a file, or every `.ifx` file under a folder, in
  place. It never rewrites a file with syntax errors: it reports them and exits with 1. With
  `--check` it writes nothing, lists the files that are not canonical and exits with 1 if there
  is any, for CI.
- **Playground.** The WebAssembly crate exports `format(source)`. A **Format** button next to
  Run and `Shift+Alt+F` (Monaco's "Format Document", through a document formatting provider)
  format the open file; formatting errors appear live like the others, with a "Format the file"
  quick fix, and their help names the button instead of the command.

## Alternatives considered

- **Keeping some of the author's line breaks** (as Prettier keeps an object literal broken when
  its first item is on a new line): a second layout for the same program, which is what the
  language rules out.
- **Allowing one blank line inside functions**, as the SPEC first said: blank lines would be a
  layout choice with no meaning to the compiler.
- **Breaking operators and method chains inside parentheses**, where a line break is allowed:
  the same expression would break inside parentheses and not in a block, and a long expression
  is clearer split into named `let`s.
- **Reporting formatting errors only when a file has no other errors**: a second round of errors
  after the first are fixed. Reporting them last gives one complete list in a useful order.
- **One error per differing line**, or a single "not formatted" error per file: the first is
  noise for a file that is badly indented throughout, the second does not say what is wrong.
- **Placing comments anywhere**, attached to the next token: a comment forces a line break after
  it, which is impossible where lines cannot break (between operands inside a block), so the
  formatter would have to move it somewhere else.
- **A diff crate such as `similar`**: the line diff is about a hundred lines, and the WebAssembly
  bundle does not grow with a dependency.
- **A separate `inflexible-fmt` crate**: no user of the formatter would avoid depending on the
  syntax crate, and the formatter needs its internals (the canonical spelling of numbers).

## Consequences

- `check`, `run`, `test` and the playground reject files that are not canonical, and
  `inflexible fmt --check examples` passes. One example changed: in
  `dataStructures/dict/main.ifx` the two-entry list given to `dict::fromList` was broken over
  four lines but fits in 94 columns, so it is now on one line (its output did not change).
- Every program embedded in the interpreter, type checker, CLI and WebAssembly tests and every
  fixture was already canonical, except one line of 101 columns in a dates test, now split with a
  `let`. No test needed a way around the check, so there is none.
- Checking an example in the playground's WebAssembly build, format included, takes a mean of
  0.39 ms (0.30 ms without the format check) and 1.1 ms for the slowest example (0.7 ms before),
  measured with `checkProject` over every example.
