# Examples and exercises

How to write the playground's examples and exercises, and what `cargo test` checks about them.

## Examples

Every example is a small project of its own in `examples/<category>/<example>/`:

- `main.ifx`, the entry, with `pub fn main(console: Console) -> Unit` (taking the capabilities it
  uses, SPEC 4.10); other modules next to it, and tests in
  `tests/` (SPEC 12.2) if the example has any;
- `description.html`, a trusted HTML fragment shown in the playground: a `<p>` saying what the
  program does, then `<h2>What to notice</h2>` and a `<ul>`;
- `output.txt`, exactly what `main` prints to stdout;
- `errors.txt`, only if `main` writes to stderr (`console.printError`): exactly what it writes;
- `exit.txt`, only if the run does not end normally with code 0: `exited with code N`, or the
  fatal error and its stack trace as the playground shows them
  (`fatal error: division by zero at main.ifx:14:3`, then one line per call).

The examples run `main` on an in-memory host, so the clock and the random numbers are fixed, a
request gets an `Err`, and the expected output is always the same; in the playground the clock
and the random numbers are real. The tests of an example build their own fake capabilities
(`test::console`, `test::net`...), so they do not depend on that host.

`examples/index.json` lists the categories and their examples, in sidebar order, with their
titles. To add an example, create its folder with those files and add it to `index.json`:
the playground finds the files by glob, so no TypeScript changes. `cargo test` checks that
`index.json` and the folders match, runs every example's `main.ifx` comparing stdout, stderr and
how it ends with those files, runs every example's tests, checks that every `.ifx` file is in
canonical form (write examples, then run `inflexible fmt` on them), and snapshots the tokens and syntax tree of every
`.ifx` file (new snapshots are created with `INSTA_UPDATE=always cargo test`; review them). Each
example folder is a separate project, so check them one at a time
(`inflexible check examples/<category>/<example>`); type names only need to be unique within an
example.

## Exercises

Every exercise is a folder `exercises/<id>/`, listed in `exercises/index.json` in the order the
playground shows (by difficulty: `warmUp` (shown as "Very easy"), `easy`, `medium`, `hard`):

- `statement.html`: the statement, with `<h2>Examples</h2>` and a `<ul>` of sample calls and
  results. It describes the problem, never the technique or the stdlib function;
- `starter.ifx`: the file the person edits, which compiles and fails at least one test;
- `tests.ifx`: the test cases; `solution.ifx`: the reference solution;
- `hints.html`: one to three hints, each an `<li>` of an `<ol>`.

The index has, for each exercise, `id` (the folder), `title`, `difficulty`, `module` and `topic`.
The topic is only for our coverage checks; the playground never reads it. `module` is the name of
the person's module: the playground and `cargo test` build a project of `<module>.ifx` (the
starter or the solution) and `tests/<module>Test.ifx` (`tests.ifx`), so `tests.ifx` imports
`<module>` (the `test` module, like all the stdlib, needs no import). A module's type has the module's name (SPEC 4.1), so an exercise that
defines `Tree` has the module `tree`.

Cases are written like any test (SPEC 12.2): `pub fn name() -> Result(Unit, String)` with
`test::equal` (an exercise about code that takes a capability can build the fake it needs with
`test::console`, `test::net` and the others). Two conventions give them more to show:

- a test whose name starts with `hidden` is a hidden case: the report shows hidden cases as a
  count ("4 hidden cases passed"), and in full only when one fails;
- the `//` comment above a test says what it calls (`// double(21)`); the report shows it as the
  case's input.

Each case runs with a limit of 5,000,000 interpreter steps (`RunOptions::max_steps`), so a loop
that never ends fails its test. The folders do not form a project, so `inflexible check` cannot
check them in place: `cargo test -p inflexible-wasm` builds the project of each exercise, checks
it (formatting included), runs the solution against the tests (all must pass) and the starter
(at least one must fail), and checks `index.json` against the folders. To add an exercise,
create the folder with those files, add it to the index, and run `inflexible fmt exercises`.
