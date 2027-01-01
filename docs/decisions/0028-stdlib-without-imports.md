# 0028. Stdlib without imports, constructors in patterns without prefix

- Status: accepted; the module `system` was removed by [0029](0029-leaner-syntax.md) (`main` asks
  for each capability as a parameter), which also settled who may build a value and the
  `pub` constructors (`Pair`, `Entry`, `Weekday`, `Order` have `pub` constructors; no
  function that only forwards to a constructor)
- Date: 2026-12-31
- Replaces in part: [0007](0007-modules-are-files.md) (imports mandatory for the stdlib, the
  prefix on constructors in patterns outside their module), [0015](0015-method-calls.md) (imports
  still needed for stdlib functions without a receiver, constants and functions passed as
  values), [0018](0018-static-type-checker.md) (a stdlib type that is not imported is an error),
  [0020](0020-match-exhaustiveness-and-reachability.md) (missing cases written with a prefix
  outside the type's module) and [0021](0021-one-way-semantic-rules.md) (a prefix in a pattern
  uses an import)

## Context

Decision 0007 made imports mandatory for every module, the stdlib included, so that reading a
call always tells where it comes from. Decision 0015 moved most calls to methods, which need no
import, and what is left of the import lines is mostly noise:

- Of the 96 `import` lines in `examples/` and `exercises/`, 63 (about two thirds) named a stdlib
  module: `import test` alone was 22 of them, then `int`, `list`, `json`, `dict`, `float`,
  `date`... No file has more than 4 imports, and none imports from a subfolder.
- A stdlib name is reserved: a project module cannot be called `list` or `json` (SPEC 4.2). So
  `list::range(1, 10)` already says where `range` comes from; the line `import list` adds no
  information. It only adds a way to be wrong (the import is missing, or left over after an
  edit) and an error to fix.
- A constructor in a pattern outside its module took the module prefix (`order::Less ->`,
  `shape::Rect(width: w, height: h) ->`, `json::String(value: s) ->`), and the prefix was often
  the only reason for an import. But the value being matched already has a type, and the type
  decides which constructors can appear. This is what 0015 did for methods: `u.contact()` finds
  `contact` from the type of `u`. A pattern is the same situation, in the other direction.
- The exhaustiveness check (0020) printed missing cases with the prefix outside the module, and
  added a note that adding the arm might also need the import.

At the same time, the roadmap mentions packages (a folder as a unit of code, and external
dependencies), and one idea on the table was to let `import geometry` bring in a whole folder.
That is weighed here too, since it is also about what an import line says.

## Decision

### 1. Stdlib modules need no import

- Every stdlib module (everything declared in `stdlib.rs`: `list`, `string`, `int`, `float`,
  `option`, `result`, `dict`, `set`, `json`, `resource`, `date`, `time`, `instant`, `duration`,
  `zone`, `weekday`, `order`, `pair`, `entry`, the capability modules `system` (gone, decision 0029), `console`,
  `files`, `env`, `clock`, and `test`) is always available: `list::range(1, 10)`,
  `test::equal(...)` and `json::parse(...)` work without an import.
- Their types are always available in type positions too: `Date`, `Json`, `Order`, `Pair`... are
  written in a signature without an import (SPEC 3.2). Only a project type needs its module
  imported.
- Writing `import list` (any stdlib module) is a compile error: "the stdlib module `list` needs
  no import", with the help "stdlib modules need no import: remove this line and write
  `list::...` directly (SPEC 4.2)". When the project also has a file with that name, the error
  is the one that already existed: the file has the name of a stdlib module.
- The `test` module stays reserved to tests. It used to be enforced at the import; it is now
  enforced where the module is written: `test::equal(...)` outside `tests/` is "the `test`
  module can only be used by tests".
- Project modules keep every rule they had: one `import` per module, the path with `::`, the last
  segment at the use site, alphabetical order, an unused import is an error, and `import user`
  makes `User` available in type positions.

### 2. Constructors in patterns are written without a module prefix

- In a pattern, a constructor is found from the type of the value it matches: the subject of the
  `match`, and for a nested pattern the type of the field or element it sits in. `order::Less ->`
  becomes `Less ->`, `shape::Rect(width: w, height: h)` becomes `Rect(width: w, height: h)`, and
  `json::String(value: s)` becomes `String(value: s)`. On a `Resource`, the same `String(value:
  s)` is the `Resource` case: the two types have constructors with the same names, and the type
  of the value tells them apart. `Some(Circle(radius: r))` on an `Option(Shape)`, and
  `Ok(Rect(...))` on a `Result(Shape, String)`, find `Circle` and `Rect` in `Shape`.
- Prelude constructors (`True`, `Some`, `Ok`...) are still found by their name. No other type can
  have a constructor with those names, so the answer is the same, and a `Some(x)` on a value that
  is not an `Option` keeps its clearer error ("this pattern matches `Option` values, but the
  value matched is `Shape`").
- Writing a module prefix on a constructor in a pattern is an error, inside and outside the
  owning module: "a constructor in a pattern takes no module prefix", labelled "remove
  `shape::`", with the help "write `Rect(width: w, height: _)`: the constructor is found from
  the type of the value it matches (SPEC 5.4)". The help quotes the pattern as written, without
  any of its prefixes.
- A name that is not a constructor of the type matched is an error that names the type and
  lists its constructors: "`Shape` has no constructor `Less`", with the help "the constructors
  of `Shape` are `Circle` and `Rect`". A type without constructors says how it is matched
  instead: `Int` and `String` with a literal, a name or `_`, a list with `[]` or `[x, ..rest]`, a
  type variable or a function with a name or `_`. A constructor of a type that is private to
  another module is the existing "type `X` is private to module `m`".
- **A pattern whose type is not known yet waits for it**, as a field access or a method call does
  (0018). The type checker knows the subject's type almost everywhere: it is the type of a
  parameter, of a `let`, or of a lambda parameter given by the call the lambda is passed to. The
  case it does not know is a lambda that is not passed anywhere: `let get = fn(x) { match x {
  Circle(radius: r) -> r } }`. There the sub-patterns are checked against fresh types, and the
  constructor is found when the type of `x` becomes known later in the same function
  (`get(shape)`). When it never does, the pattern is an error: "cannot infer the type of the
  value matched by `Circle`", with the help that a constructor in a pattern is found from the
  type it matches, and that a lambda gets the types of its parameters from the call it is
  passed to.
- Constructors in expressions (building values) keep their rules: the prefix outside the owning
  module, and only the owning module builds values of its type (SPEC 4.6).
- Missing cases (0020) are printed without a prefix in every module: `Rect(width: _, height: _)`,
  `Equal`, `Monday`. The case can be pasted as an arm as it is, and needs no import.
- Since a pattern no longer writes a module name, a module imported only to write patterns
  becomes an unused import, and that is reported like any other.

### 3. Packages stay a candidate

Nothing changes for folders: a subfolder is still part of a module path (`import
geometry::shape`), and each module is imported on its own. Packages are left for when there are
external dependencies (see Alternatives and `CANDIDATES.md`).

## Alternatives considered

- **Keep stdlib imports.** They tell nothing a prefix does not: stdlib names are reserved, so
  `list::` can only be the stdlib module. Two thirds of the import lines were of this kind.
- **Import stdlib modules implicitly only when used, but still allow `import list`.** Two ways
  to write the same program, against the first rule of the language.
- **Keep prefixes in patterns outside the owning module.** The prefix repeats what the type of
  the value already says, and it was the main reason to import a module that is otherwise only
  reached through methods. 0015 made the same trade for methods.
- **Allow both `Less` and `order::Less` in patterns.** Two spellings of the same pattern.
- **Resolve pattern constructors by name, looking at every visible type.** It breaks as soon as
  two types share a constructor name (`Json` and `Resource` share all seven), and it would make
  adding a type to a project able to break patterns elsewhere. The type of the value is the only
  answer that never changes when unrelated code changes.
- **Reject a pattern whose type is not known at that point**, instead of letting it wait. Simpler
  to build, but it would refuse a lambda that the same function then calls with a value, which
  field accesses and method calls already accept (0018). The two should behave the same.
- **Drop the prefix on constructors in expressions too.** Out of scope: outside its module a
  value is built by the module's functions anyway (SPEC 4.6), so a prefixed constructor in an
  expression only appears in its error message.
- **A folder is a package**: `import geometry` exposes all the modules of the folder, and the
  modules of one folder see each other without an import. Rejected for now:
  - Reading a call no longer tells where it comes from (0007): `shape::circle` could come from
    any imported folder.
  - Adding a file to a folder can break files that were not touched: two imported folders that
    both gain a module of the same name make every use of that name ambiguous.
  - An import no longer tells which modules a file uses, so it stops documenting dependencies.
  - It adds a concept with its own rules: the project root cannot be imported as a package,
    names can clash between folders, and a folder's modules see each other by a different rule
    than the rest of the project.
  - The problem does not exist yet: no file in the repository has more than 4 imports, and none
    uses a subfolder.
- **`import a::{b, c}`** (several modules in one line) and **`import ... as`**: each is a second
  way to write an import, and neither is needed with files this small.

## What changes

- **Loader** (`loader.rs`): a one-segment import that names a stdlib module is the error above;
  an import can only reach a project module (the `Native` import target is gone).
- **Resolver** (`resolve.rs`): a `module::` prefix that names a stdlib module resolves to it
  without an import (`test` only inside `tests/`); the types of every stdlib module are always
  registered. A constructor pattern that is not a prelude one is left *pending*: its
  sub-patterns are lowered (so their bindings get their slots), and a last pass, after type
  checking, reads the constructor the type checker found, checks the fields against it with the
  same messages as before, and writes the final pattern. A prefix in a pattern is reported and
  then ignored, so the rest of the pattern is still checked. The interpreter never sees a
  pending pattern: a program with one does not compile.
- **Type checker** (`typeck`): every stdlib type is in the namespace of every module. A pending
  constructor pattern is resolved from the subject type (after substitution), or deferred with
  the field accesses and method calls of the function when that type is a variable. The
  exhaustiveness rows are built at the end of the function, when every pattern has its
  constructor; a `match` whose deferred pattern had an error is not checked for missing cases.
  The printer of missing cases writes no prefix.
- **"One way" rules** (`oneway.rs`): a prefix in a pattern no longer uses an import; a stdlib
  prefix never marks a file as unresolved; the help for a forwarding lambda no longer suggests
  importing a stdlib module; the unused-import help says that constructors in patterns need no
  import either.
- **SPEC**: 3.2 (type names), 3.5, 4.2, the table and rules of 4.3, 5.3, 5.4, section 9, the
  pattern grammar in 10.4, the examples of 11 and 12.2.
- **Programs**: every stdlib import was removed from the examples, the exercises (tests,
  solutions, starter code), the test fixtures and the Rust tests, and every prefixed
  constructor pattern lost its prefix. The landing page sample and the playground's completion
  text were updated. No example prints anything different.
- **Tests**: fixtures for a stdlib import and for `test` outside `tests/`, for prefixed patterns
  (inside and outside the owning module, nested, prelude), for a constructor of another type
  (`Color`, `Int`, a type variable, `Json`), for a pattern whose type is never known, for stdlib
  types without an import and a project type without one, and for a module imported only for
  patterns; type checker tests for the same rules and for nested patterns on `Option` and
  `Result` of a project type; an interpreter test that runs nested patterns on a type the
  module never imports, a pattern inside a lambda that waits for its type, and `String(value:
  s)` on both a `Json` and a `Resource`.
