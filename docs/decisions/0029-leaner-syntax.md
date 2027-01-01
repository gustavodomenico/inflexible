# 0029. Leaner syntax: interpolation calls `toString`, `main` asks for its capabilities, `pub` constructors

- Status: accepted; extended by [0030](0030-command-line-essentials.md) (two more capabilities,
  `Random` and `Process`, at the end of the order `main` and tests take them in) and by
  [0031](0031-network-and-http-client.md) (`Net`, after them); replaced in part by
  [0032](0032-capability-mocks-in-tests.md) (a test no longer asks for capabilities as
  parameters and gets test versions of them: it builds fakes)
- Date: 2027-01-01
- Replaces in part: [0002](0002-functional-static-immutable.md) and
  [0007](0007-modules-are-files.md) (values built and copied only inside their module),
  [0006](0006-interpolation-instead-of-concatenation.md) (interpolated expressions must be
  `String`), [0023](0023-pairs-zip-padding-and-weekday-names.md) (`pair::new`) and
  [0027](0027-effects-and-resources.md) (`main(system: System)`, `test::system()`)

## Context

With the type checker (0018), methods (0015) and the stdlib without imports (0028) in place, a
count over `examples/` and `exercises/` shows where programs still spend words on nothing:

- **`.toString()` inside interpolations.** Of the 104 `.toString()` calls in the `.ifx` files,
  92 were the last step of an interpolation: `"{total.toString()} items"`. Interpolation only
  accepted `String`, so the call was always required, and it never said anything the type of the
  value did not already say. Every `Int`, `Float`, `Date` or project type that has a conversion
  to text has exactly one, its module's `toString` (SPEC 3.4), so there is no choice to make.
- **`System` as a parameter that is only unpacked.** All 39 examples had
  `pub fn main(system: System) -> Unit`. 38 of them started with
  `let console = system.console()`, the remaining one wrote `system.console().print(...)`, and
  one also took `system.clock()`. `System` itself was never passed anywhere: it only existed
  to hand out the four capabilities. The signature said "this program may do anything", while
  the body used one capability. `test::system()` was used by no example and no exercise, only by
  the CLI's own fixtures.
- **Functions that only forward to a constructor.** 0002 and 0007 said that values are built and
  copied only inside their module, so a type whose values need no checking still had to offer a
  function per constructor: `sizeError::missingSide(label)`, `point::new(x, y)`,
  `rectangle::new(corner, width, height)`, `shape::circle(radius)`, `shape::rect(width, height)`
  in the examples, `tree::empty()` in an exercise, and in the stdlib `pair::new` and `entry::new`
  (15 calls each across examples and exercises). Each is a second spelling of its constructor,
  with positional arguments in place of named fields, and nothing to check.
- **`result::isOk`** was used by no example and no exercise. It is `r.toOption() != None`, the
  same combination that made 13.1 rule 7 leave out `option::isSome`.

Other candidates were weighed against the same counts: field punning in constructors
(`User(name, age)` for `User(name: name, age: age)`), skipping fields in patterns with `..`, a
`Pair` in the prelude replacing `Entry`, and one type for `Json` and `Resource`. They are in
Alternatives.

## Decision

### 1. Interpolation calls the `toString` of the value's module

- `{e}` in a string accepts a `String`, inserted as it is, or a value of any type whose module
  has `toString(x: T) -> String` visible where the string is written. The interpolation calls
  that function: `"{n} items"` is `"{n.toString()} items"`, and `"at {p}"` with `p: Point` calls
  `point::toString`. The function is found at compile time from the type, as a method is (0018),
  and the compiler writes the call into the program, so the interpreter never looks for a
  `toString` at run time and there is no generic one.
- A type without a `toString` cannot be interpolated: "`` `Bool` has no `toString`, so it cannot
  be interpolated ``", labelled with the type, with a help for each kind of type: a `match` for
  `Bool` and `Order`, `join` for a `List(String)` and `map(int::toString).join(", ")` for other
  lists, `match` or `withDefault` for an `Option`, a parameter such as `show: fn(T) -> String`
  for a type variable, "call it, and interpolate what it returns" for a function, and for a
  project type "add `pub fn toString(value: Point) -> String` to module `point`, or interpolate
  its fields, such as `{p.x}`".
- A `toString` that is private to another module is "`` `meters::toString` is private, so a
  `Meters` cannot be interpolated here ``", with the help to mark it `pub`.
- A `toString` that does not return `String` is not called: "`` `json::toString` returns
  `Result(String, String)`, not `String`, so interpolation cannot call it ``". For `Json` and
  `Resource` the help says that `toString` reads the text of a JSON (or YAML) string and fails on
  any other value, so take the text out first with `?`, or write the whole document with
  `json::serialize`. For a project type the help says to call it and handle what it returns.
- Calling `toString()` as the last step inside `{...}` is an error: "interpolation already calls
  `toString`", labelled "called by the interpolation too" on the `toString` name, with the help
  "write `{n}` (SPEC 2.6)" (the expression without the call). It applies to the stdlib and to
  project `toString` functions alike. A `toString()` followed by another call is not the last
  step: `{x.toString().padStart(2, " ")}` is valid.
- A string that is only one interpolation stays an error, now for every type. For a `String`:
  "a string that is only an interpolation of a `String` is that `String`", help "write `name`".
  For any other type: "a string that is only an interpolation of `Int` is its `toString()`",
  help "write `n.toString()`", with parentheses when the expression needs them
  (`(a + b).toString()`).

### 2. `main` and tests ask for the capabilities they use

- `main` takes as parameters the capabilities it uses, and nothing else, in a fixed order:
  `Console`, `Files`, `Env`, `Clock`, each at most once. `pub fn main() -> Unit` is a valid
  program. The host gives `main` exactly what it asks for. Only the types matter: the parameter
  names are free, as for any parameter.
- Errors, each with the help "write `pub fn main(console: Console, clock: Clock) -> Unit`
  (SPEC 4.10)" built from the capabilities the signature names, in order and once each:
  - a parameter that is not a capability: "`` `main` takes only capabilities, but `n` is `Int` ``";
  - a capability taken twice: "`` `main` takes `Console` twice ``" (labels "second time" and
    "first time");
  - out of order: "`` `Console` comes before `Clock` in the parameters of `main` ``" (labels "out
    of order" and "`Clock` is here");
  - a return type other than `Unit`: "`` `main` must return `Unit` ``";
  - the old form: "there is no `System` any more", labelled "not a type", whose help builds the
    signature from the capabilities the body took from the old parameter
    (`system.console()` becomes `console: Console`) and adds "use them directly
    (`console.print(...)`, not `system.console().print(...)`)".
- A capability that `main` never uses is an unused parameter, reported like any other
  (SPEC 1), whose help says to remove it. The special error "`main` never uses its `system`"
  is gone: a `main` that uses nothing takes nothing.
- **Tests take capabilities the same way.** A test (a `pub fn` in `tests/`) returns
  `Result(Unit, String)` and its parameters follow the rules of `main`; the messages say "the
  test `name`" and the help ends with "or remove `pub` if it is a helper". The runner gives
  each test the test version of what it asks for, which is what `test::system()` gave before:
  a `Clock` fixed at 2000-01-01T00:00:00Z in UTC, a `Console` with no input whose output is
  captured and shown when the test fails, an `Env` with no arguments, and, in the CLI, the real
  files and environment variables (in the playground, files in memory and no variables).
- The `System` type, the `system` module and its four methods, and `test::system()` are removed.
  A capability still has no constructor (SPEC 4.6); the help of "unknown constructor `Clock`"
  now says that `main` and tests ask for it as a parameter, and the host gives it.
- The convention of SPEC 4.10 stays: a printing helper takes `console: Console` as its first
  parameter, and a one-line callback captures the `console`.

### 3. `pub` constructors

- A constructor may be marked `pub`, on its own line in the type:
  `pub MissingSide(label: String)`. The grammar is
  `constructor = [ "pub" ] upperIdent [ "(" fieldDecl { "," fieldDecl } [ "," ] ")" ] NL`. The
  formatter keeps `pub ` before the name; a `pub` followed by a PascalCase name inside a type
  never starts a new declaration.
- Outside its module, a `pub` constructor builds values and copies them with changes, with the
  module prefix: `point::Point(x: 1, y: 2)`, `point::Point(..p, x: 3)`. A private constructor
  outside its module is still "values of type `Shape` can only be constructed inside module
  `shape`", now labelled "the constructor is not `pub`", with the help to call a function of
  the module that creates the value or to mark the constructor `pub` (`pub Square`). A
  constructor written without its prefix outside its module gets the help "write
  `point::Point`" when it is `pub`.
- A type whose values have invariants keeps its constructors private: `User` in the records
  example, and in the stdlib `Date`, `Time`, `Instant`, `Duration`, `Zone`, `Json` and
  `Resource`. The help for those stdlib types says so: "call a function of `date` that creates
  the value: `Date` checks its values (SPEC 4.6)".
- **A function that only forwards to a constructor is an error.** When the whole body of a
  function is a constructor of its module's type, whose fields are exactly the function's
  parameters, in order, every field given (or a constructor without fields and a function
  without parameters), the function is a second spelling of the constructor: "`` `new` only
  passes its parameters on to the constructor `Point` ``", labelled "the same as `Point`". For a
  `pub` function the help is "mark the constructor `pub` and call `point::Point(x: ..., y: ...)`
  (SPEC 4.6)" (only "call `point::Point(...)`" when the constructor is already `pub`); for a
  private one it is "call the constructor directly: `Point(x: ..., y: ...)` (SPEC 4.6)". A
  function that checks a value, converts it, reorders the fields or fills in one of them is not
  covered.
- In the stdlib, the constructors of `Order` (`Less`, `Equal`, `Greater`), `Weekday` (the seven
  days), `Pair` and `Entry` are `pub`: a compare function of a project returns `order::Less`,
  and a pair is `pair::Pair(first: a, second: b)`. `pair::new` and `entry::new` only forwarded,
  so they are removed from the type declarations, the interpreter, the playground's
  completions and the SPEC.

### 4. `result::isOk` is removed

It is `r.toOption() != None`, a simple combination of two functions (13.1, rule 7), and nothing
used it. It is removed from the same four places.

### 5. Choices made while implementing

Each had more than one reasonable answer; the one that keeps a single way was taken.

- **`system` is not reserved any more.** With the `system` module gone, a project may have a
  `system.ifx` and a type `System`. The "there is no `System` any more" error only fires when
  no project type has that name.
- **Constants interpolate through `toString` too.** A constant cannot call a function (SPEC
  4.9), so the call an interpolation makes is allowed there, and `"{limit}"` in a constant is
  not the single-interpolation error: it is the only way a constant can write another one as
  text.
- **A private `main`** (in a file where `main` is not the entry) follows the same signature
  rules, as it did with `System`.
- **The interpolation call is in the program, not in the interpreter.** After type checking,
  each interpolated value that is not a `String` is rewritten into a call of the `toString` the
  checker found (a native or a project function), so the interpreter's string building did not
  change.
- **The forwarding rule counts a constructor without fields.** `fn empty() -> Tree { Leaf }` is
  the constructor `Leaf` under another name. In the exercise that had it, the starter keeps a
  different representation, so `empty` became a constant, `pub let empty: Tree = Leaf`: a
  constant is a value, not a second way to call a constructor.
- **In the stdlib, `pub` is all or nothing per type**: every constructor of `Order`, `Weekday`,
  `Pair` and `Entry` is `pub`, and none of the other types'.
- **The syntax crate's format fixtures** were left with their old programs: they test layout,
  not meaning, and never reach the type checker.

## Alternatives considered

- **Keep interpolation `String`-only.** 92 of 104 `toString()` calls existed only for it, and
  each said nothing the type did not say.
- **Let interpolation show any value with a generic conversion**, as the test runner does for
  "expected" and "actual". It would invent a text form for types that have no natural one
  (`Bool`, `Option`, functions), and add a second way to turn a value into text next to the
  module's `toString`. The rule chosen reuses the one conversion a type already has.
- **Allow `{n.toString()}` as well as `{n}`.** Two spellings of the same string.
- **Keep `System` and add `main(console: Console)` as another form.** Two entry signatures.
- **Capabilities in any order.** The same program would have several valid signatures, and a
  reader would have to look for a capability instead of knowing where it is. The order is the
  one the SPEC always listed them in.
- **Allow unused capabilities in `main`**, so that it could ask for everything. The signature
  would stop saying what the program does; every other unused parameter is already an error.
- **Keep `test::system()` for tests.** Tests would reach the world one way and `main` another.
- **Make every constructor public**, dropping private constructors. Invariants such as a
  validated `User` or a `Date` that is always a real day would stop being guaranteed.
- **`pub` on the type for all its constructors at once** (`pub(constructors) type`). A type can
  reasonably have one case anyone may build and another that needs checking; one keyword per
  constructor says exactly which, with the keyword that already means "visible outside".
- **Keep forwarding functions allowed next to `pub` constructors.** Two ways to build the same
  value.
- **Field punning (`User(name, age)`).** Rejected: it would be a second way to write a
  constructor argument, and positional-looking arguments would blur the line with calls, which
  are positional. Named fields are what makes a constructor readable at the call site.
- **`..` to skip fields in patterns (`Point(x: x, ..)`).** Rejected: the repository has only 8
  `field: _` in patterns, and listing every field keeps a pattern complete, so adding a field
  shows every pattern that must think about it.
- **`Pair` in the prelude, replacing `Entry`.** Rejected: `Entry` names what a dictionary holds
  (`key`, `value`), which `first` and `second` do not (0023), and both are one prefix away
  without an import (0028).
- **One type for `Json` and `Resource`.** Rejected: 0024 kept them apart on purpose, since a
  resource is checked at compile time and a JSON document is read at run time; the decision had
  no new evidence against it.

## What changes

- **Syntax** (`inflexible-syntax`): `Constructor` has a `public` flag; the parser reads `pub`
  before a constructor, and a `pub` followed by a PascalCase name never starts a declaration;
  the formatter and the AST dump print it.
- **Stdlib declarations** (`stdlib.rs`): each type says whether its constructors are `pub`
  (`Order`, `Weekday`, `Pair`, `Entry`); the `system` module, `test::system`, `result::isOk`,
  `pair::new` and `entry::new` are gone; the capabilities are `Console`, `Files`, `Env`, `Clock`
  in that order.
- **Resolver** (`resolve.rs`): `pub` constructors can be built and copied outside their module
  with the prefix; the old unused-`system` error is gone; each module lists, for its `pub`
  functions that take only capabilities, which capabilities they take, so the runners know what
  to pass; a last pass rewrites each interpolated non-`String` value into a call of its
  `toString`.
- **Type checker** (`typeck`): the signature rules of `main` and tests above; interpolation finds
  the `toString` of the value's type (waiting for the type when it is not known yet, as a method
  call does) and reports the errors above; the single-interpolation rule for every type.
- **"One way" rules** (`oneway.rs`): `toString()` as the last step of an interpolation, and
  functions that only forward to a constructor.
- **Interpreter and runners** (`inflexible-eval`, `inflexible-cli`, `inflexible-wasm`): the
  `system` natives and `test::system` are gone; `main` and each test are called with the
  capabilities they ask for (`capabilities(program, module, name)`), real ones for `main` in the
  CLI, the browser's clock in the playground, and the test versions for tests in the CLI, the
  playground and the exercise checker.
- **SPEC**: 2.6, 3.1, 3.4, the table and rules of 4.3, 4.6, 4.9, 4.10, the example of 8.4,
  section 9, the grammar in 10.2, the examples of 11, 12.2, 13.1 (rules 7 and 8) and the tables
  of 13.2.
- **Programs**: 92 `toString()` calls removed from interpolations in the examples and
  exercises; the 39 `main` functions of the examples take `console: Console` (one also
  `clock: Clock`); 8 forwarding functions removed (7 in the examples, `tree::empty` in an
  exercise, which became a constant) with their types' constructors made `pub`; every
  `pair::new` and `entry::new` became the constructor. The examples print the same output. The
  CLI, interpreter, type checker and wasm test programs, the landing page samples, the
  playground's completions and cheat sheet, and the docs were migrated the same way.
- **Examples**: a new one, *Public constructors*, sorts a to-do list with a compare function
  that builds `order::Less` and `order::Greater`, and reports errors of a type with `pub`
  constructors that `main` builds; the descriptions that described the old rules were
  rewritten. *The clock* shows a `main` with two capabilities, and *Custom types* and *Custom
  error types* interpolate project types through their `toString`.
- **Tests**: type fixtures for interpolation (every kind of type without `toString`, a private
  one, one that returns another type, `Json`), the single-interpolation rule for `Int` and
  expressions, `pub` constructors (outside the module, copies, a private one, the prefix,
  `Date`), the signature rules (out of order, twice, not a capability, the return type, the old
  `System`, tests); one-way fixtures for `toString()` in an interpolation and for forwarding
  functions (`pub` and private, a constructor without fields, a constructor already `pub`) and
  for an unused capability; parser and formatter tests for `pub` constructors; a CLI test that
  runs tests asking for every capability.
