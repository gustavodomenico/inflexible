# 0025. Playground exercises

- Status: accepted
- Date: 2026-12-31

## Context

The playground teaches by examples: a person reads a program and its output. Reading is not
enough to learn a language; the person has to write code and find out what the compiler says.
Everything needed to check an answer already exists: the playground runs programs in the browser
(WebAssembly), and the language has native tests (`inflexible test`, the `testing` examples). An
exercise is an example whose tests are written by us and whose function body is written by the
person.

There is one design risk: grouping exercises by theme ("lists", "recursion", "strings") tells the
person which tool to use before they have read the material. Choosing the tool is part of the
exercise.

## Decision

- **An "Exercises" tab** next to "Examples" in the playground, with its own folder `exercises/`
  and index `exercises/index.json`. The index lists exercises in a single sequence ordered by
  difficulty. It has no theme categories.
- **Difficulty is the only grouping**: Warm-up, Easy, Medium, Hard. The title and the statement of
  an exercise describe the problem in the domain's words ("sum of the even numbers"), never the
  technique or the stdlib function ("use `list::filter`"). The person looks at the examples and
  the SPEC to find what applies. A tag with the topic is kept in the index for our own use
  (coverage checks), but the UI does not show it.
- **One folder per exercise**:
  - `statement.html`: the statement, with sample inputs and outputs;
  - `starter.ifx`: the signature and a body that compiles but is wrong;
  - `tests.ifx`: the test cases, which call the function of the person's module;
  - `solution.ifx`: the reference solution, shown only on request;
  - `hints.html`: optional, shown one hint at a time.
- **Checking runs in the browser**: the playground builds a program from the person's file and
  `tests.ifx`, and runs it through the same path as `inflexible test`. The person edits only the
  starter file; `tests.ifx` is added by the playground and is not shown for editing.
- **Visible and hidden tests**: the sample cases of the statement are visible. Other cases are
  hidden, shown as "3 hidden cases passed", so that returning the sample outputs is not enough.
  When a hidden case fails, the report shows its input and the expected and actual values; seeing
  the failure is how the person learns what was missed.
- **Interface**:
  - the list shows number, title, difficulty and a "solved" mark kept in `localStorage`;
  - the layout is the one of the examples: the list on the left, the statement in the middle and
    the editor on the right, with the starter code loaded;
  - the actions are "Run tests", "Reset", "Show hint" and "Show solution"; the solution unlocks
    after three runs of the tests or when the exercise is solved;
  - the test report lists each case with a pass or fail mark and a counter ("4 of 6 passed");
  - when all cases pass, a message and a "Next exercise" button appear.
- **A step limit** for programs run as exercises, so that an infinite loop ends with an error
  instead of freezing the tab. The recursion depth limit already covers deep recursion.
- **A check for the repository**: `inflexible test` runs every `solution.ifx` against its
  `tests.ifx`, and the starter must fail at least one test. This keeps the exercises correct as
  the language changes.
- **Exercises obey the language rules**: formatting, naming and the "one way" rules apply to
  `starter.ifx`, `tests.ifx` and `solution.ifx` like to any other program.

## The first twenty exercises

Ordered by difficulty, in the order the person sees them. The titles are the neutral ones used in
the index. The topic after each is only for our coverage check and is not shown.

Warm-up

1. **Double it**: return twice a number. (functions, arithmetic)
2. **Greeting**: build the text "Hello, NAME!" from a name. (string interpolation)
3. **Is it even?**: tell whether a number is even. (comparison, remainder)
4. **Larger of two**: return the larger of two numbers. (`match` on a condition)

Easy

5. **Sum of a list**: add all the numbers of a list. (list reduction)
6. **Count the vowels**: how many vowels a text has. (strings, counting)
7. **Squares of the odd ones**: from a list of numbers, the squares of the odd ones, in order. (list transformation)
8. **Reverse a text**: the same text backwards. (strings, lists)
9. **Largest in a list**: the largest number, or nothing when the list is empty. (`Option`)
10. **Parse a quantity**: turn "12" into a number, or an error message when it is not a number. (`Result`)

Medium

11. **Factorial**: n times n-1 times ... times 1, for large n too. (recursion, big numbers)
12. **Palindromes**: tell whether a text reads the same both ways, ignoring case and spaces. (strings)
13. **Word frequency**: count how often each word appears in a sentence. (dictionaries)
14. **Remove duplicates**: keep the first occurrence of each element, in order. (lists, recursion)
15. **Fibonacci without waiting**: the 5,000th Fibonacci number, quickly. (tail recursion, accumulators)
16. **Days until**: how many days between two calendar dates. (dates)

Hard

17. **Binary search tree**: define a tree type, insert numbers, and list them in order. (user types, recursion)
18. **Balanced brackets**: tell whether `()[]{}` are closed in the right order. (lists as stacks, recursion)
19. **Roman numerals**: convert a number from 1 to 3999 to Roman numerals. (tables, recursion)
20. **Expression evaluator**: evaluate `"2 + 3 * 4"` with the usual precedence, with an error for invalid text. (parsing, `Result`, types)

The order inside a difficulty goes from the most direct to the one that needs the most steps.
Every exercise must be solvable with the stdlib that exists; if writing one reveals a missing
function, that goes to a separate decision (as in ADR 0023), not into the exercise.

## As built

- `exercises/index.json` has, for each exercise, `id` (the folder), `title`, `difficulty`
  (`warmUp`, `easy`, `medium`, `hard`), `module` and `topic`. The module is the name of the
  person's file: a module's type has the module's name (SPEC 4.1), so the binary search tree
  needs `tree`, not one shared name. The project that runs is `<module>.ifx` plus
  `tests/<module>Test.ifx`.
- Visible and hidden cases are plain tests. A name that starts with `hidden` marks a hidden case,
  and the `//` comment above a test says what it calls, which is the "input" shown when a hidden
  case fails. No separate metadata file: the cases and their labels live in `tests.ifx`.
- The wasm crate exports `runTests(files, entry)`, which returns one entry per test, in file
  order: name, hidden, call, passed, expected, actual and message. `expected` and `actual` come
  from the message of `test::equal`.
- The step limit is `RunOptions::max_steps`, counted per call (so per test) in steps of the
  interpreter's machine, with 5,000,000 for the exercises. When a test reaches it, the tests after
  it are not run.
- The layout is the same as the examples (list, statement, editor), so switching tabs does not
  move anything; the list of exercises is in the sidebar, beside the Examples tab. The "Quick reference" of the examples
  is hidden in the exercises, since it lists the tools.
- `cargo test -p inflexible-wasm` checks the folders and the index, the solutions, the starters,
  the formatting and the number of visible and hidden cases (the count of 20 is fixed there).
  `inflexible check` cannot check the folders in place, because they do not form a project.

## Alternatives considered

- **Grouping by theme**: a list or a menu with "Lists" and "Recursion" shows the answer to "which
  tool applies". Rejected: choosing is the skill being trained. A flat list by difficulty keeps
  that open, and the topic tag remains available to us.
- **Showing the tests for editing**: the person could change a failing test. Rejected; the tests
  are the specification.
- **A server that stores progress and checks answers**: needs accounts, storage and sandboxing,
  and breaks the "everything runs in the browser" property. `localStorage` is enough for a mark
  of solved exercises.
- **Only visible tests**: the person can match the samples without solving the problem. Rejected
  in favor of hidden cases that show their input when they fail.
- **Showing the solution at once**: removes the effort. It unlocks after attempts instead, and a
  hint comes first.

## Consequences

- The playground gets a second mode (exercise) with a statement panel, a test report and local
  progress; the examples mode is unchanged.
- The test runner of the wasm crate is exposed to the playground with a per-case report (name,
  pass or fail, expected and actual), not only a final text.
- A step limit is added to the interpreter, used by the playground exercises (and available to
  the CLI later).
- `exercises/` is checked by the repository's tests, so an exercise cannot go stale silently.
- Writing the twenty exercises with statements, hidden cases, solutions and hints is the largest
  part of the work, larger than the interface.
