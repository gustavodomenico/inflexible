# Inflexible: language specification

The reasons behind each rule are in [decisions/](decisions/); milestones are in
[ROADMAP.md](ROADMAP.md) and ideas not decided yet in [CANDIDATES.md](CANDIDATES.md). The history
of this document is its git history.

Inflexible is a functional, statically typed and fully immutable language.
The name comes from its central rule: **there is exactly one way to do each thing**.

Source files use the `.ifx` extension.

---

## 1. Philosophy

> Inflexible has exactly one way to do each thing. When two forms express the same idea, one of
> them is removed. Readability beats brevity. Explicit beats implicit. The compiler enforces the
> rules, not conventions.

Direct consequences:

- **There are no warnings.** Code is either correct or a compile error.
- **Nothing may be left over.** An unused `let`, parameter, pattern binding or import is an
  error, and so is a private function or constant that no public declaration of its module uses,
  directly or through other declarations (a function that only calls itself is unused). A lambda
  names a parameter it does not use `_` (4.8), and a pattern writes `_` for a value it does not
  use (5.4); a top-level function has no unused parameters. Public declarations are the module's
  interface and are never reported (decision 0021).
- **Layout is unique too.** Code that is not in canonical format does not compile (section 8).
- When a future decision has two reasonable alternatives, the one that keeps a single way of
  expressing the idea wins.

---

## 2. Lexical structure

### 2.1 Encoding and lines

- Files are UTF-8, use LF line endings and end with a newline.
- There are no semicolons. Declarations, `let`s and `match` arms are separated by newlines.
  Newlines inside `( )` and `[ ]` are not separators, so calls, parameter lists and list
  literals can span several lines.

### 2.2 Comments

- The only comment is the line comment `//`, and it **always sits on its own line**. A comment at
  the end of a line of code is an error.
- There are no block comments and no `///`.
- **Documentation:** a block of `//` lines immediately above a top-level `fn`, `type` or `let`,
  with no blank line in between, is the documentation of that declaration, whatever the
  indentation of the lines.

```
// Computes the n-th Fibonacci number.
// Counting starts at fib(0) == 0.
pub fn fib(n: Int) -> Int {
  fibStep(n, 0, 1)
}
```

### 2.3 Identifiers

| Category | Form | Examples |
|---|---|---|
| values, functions, parameters, modules, folders | camelCase | `userName`, `parseHttpUrl`, `httpClient` |
| types, constructors, type variables | PascalCase | `User`, `HttpClient`, `T`, `Element` |

Rules enforced by the compiler:

- ASCII letters and digits only; starts with a letter.
- **Two consecutive uppercase letters are forbidden**: acronyms are written as words
  (`userId`, `HttpUrl`; never `userID`, `HTTPUrl`).
- The `_` character **never** appears in identifiers.

### 2.4 Keywords

```
fn  pub  type  let  match  import  and  or  not
```

`True`, `False`, `Some`, `None`, `Ok`, `Err` and `Unit` are not keywords: they are constructors
defined in the prelude (section 3.1).

### 2.5 Numeric literals

**Integers:** decimal only. There is no hexadecimal, binary or octal.

- No leading zeros (`0` is valid; `007` is an error).
- Up to 4 digits: no separator (`7`, `1000`).
- 5 digits or more: the `_` separator is **mandatory**, in groups of 3 counted from the right.

```
1000          // ok
10_000        // ok
1_000_000     // ok
10000         // error: write 10_000
1_000         // error: separator only from 5 digits on
1_0000        // error: groups of 3
```

**Floats:** always with digits on both sides of the point.

- The integer part follows the integer rules (`1_000_000.5`).
- The fractional part has no separator and does not end in zero, except when it is exactly `0`
  (`1.5`, `1.0`, `2.25`; never `1.50`).
- There is no `1.`, `.5` or scientific notation.
- A float literal too large for a 64-bit float is an error.

Negative numbers are the unary `-` operator applied to a literal (`-5`, `-0.5`). `Float` has one
zero: `-0.0`, however it comes about (`-0.0`, `0.0 * -1.0`, `0.0 / -1.0`, `-1.0 % 1.0`,
`"-0.0".toFloat()`, a number of JSON or YAML), is the value `0.0`, so it is never printed as
`-0.0` (3.5).

### 2.6 Strings

- Double quotes only. There are no single quotes and no multi-line strings.
- Valid escapes, and only these: `\n`, `\t`, `\"`, `\\`, `\{`.
- A regular expression (`regex::pattern`, 13.2) is written in a string literal like any text, so
  each backslash of the pattern is doubled and a `{` that opens a repetition is written `\{`:
  `\d{2,3}` is `"\\d\{2,3}"`. The help of an invalid escape says so (decision 0036).
- **Interpolation:** `{expression}` inside a string inserts the text of the value of the
  expression (decision 0029). A `String` is inserted as it is. A value of any other type is
  inserted through the `toString` of its type's module, which the interpolation calls: `{age}`
  is `age.toString()`, `{p}` with `p: Point` calls `point::toString`. The call is decided at
  compile time from the type, like a method call (4.3); there is no generic `toString` at run
  time.

```
"hello, {name}"
"{name} is {age} years old"
"at {p}, {distance.round()} meters away"
"literal brace: \{"
```

- The value's module must have a function `toString(x: T) -> String`, visible where the string
  is written (`pub` when the string is in another module). A type without one cannot be
  interpolated, and the error says how to turn it into text: `Bool` and `Order` with a `match`,
  a `List(String)` with `join`, an `Option` with `match` or `withDefault`, a type variable by
  taking the conversion as a parameter (`show: fn(T) -> String`), a project type by adding
  `pub fn toString(value: Point) -> String` to its module. A `toString` that does not return
  `String` is not called: `json::toString` and `resource::toString` return a `Result` (13.2),
  so a `Json` or `Resource` is turned into text first, with `?` or `json::serialize`.
- Calling `toString()` as the last step of an interpolation is an error, since the
  interpolation calls it already: `"{n.toString()} items"` is written `"{n} items"`. A
  `toString()` followed by another call is not the last step and stays:
  `"no. {x.toString().padStart(2, " ")}"`.
- A string that is only one interpolation is an error, whatever the type: `"{name}"` is a second
  spelling of `name`, so the compiler says to write `name`, and `"{n}"` is `n.toString()`. A
  string with text around the interpolation, or with several (`"{a}{b}"`, `"x{a}"`), is valid.
  In a constant, which cannot call a function (4.9), `"{limit}"` is the one way to write another
  constant as text.

- A line that exceeds 100 columns because of a string literal is an error: split the text into
  `let`s. Long texts belong in resource files (section 13, module `resource`).

---

## 3. Types

### 3.1 Built-in types (prelude)

| Type | Description |
|---|---|
| `Int` | **arbitrary precision** integer: never overflows |
| `Float` | 64-bit floating point; `NaN` and `Infinity` do not exist, and there is one zero (`-0.0` is `0.0`, 2.5) |
| `Bool` | `type Bool { True False }` |
| `String` | immutable UTF-8 text; the unit of text is the grapheme |
| `List(T)` | immutable sequence (persistent vector) |
| `Option(T)` | `Some(value)` or `None` |
| `Result(T, E)` | `Ok(value)` or `Err(error)` |
| `Unit` | `type Unit { Unit }`: the "nothing useful" value |
| `Dict(K, V)` | immutable dictionary; built with the `dict` module (13.2) |
| `Set(T)` | immutable set; built with the `set` module (13.2) |
| `Console` | standard output, standard error and input; `main` asks for it, a test builds a fake (4.10, 12.2, 13.2) |
| `Files` | reading and writing text files; `main` asks for it, a test builds a fake (4.10, 12.2, 13.2) |
| `Env` | command line arguments and environment variables; `main` asks for it, a test builds a fake (4.10, 12.2, 13.2) |
| `Clock` | the current instant and time zone; `main` asks for it, a test builds a fake (4.10, 12.2, 13.2) |
| `Random` | random numbers; `main` asks for it, a test builds a fake (4.10, 12.2, 13.2) |
| `Process` | the exit code and other programs; `main` asks for it, a test builds a fake (4.10, 12.2, 13.2) |
| `Net` | HTTP requests; `main` asks for it, a test builds a fake (4.10, 12.2, 13.2) |

Built-in types and their constructors are always available, without `import` and without a
prefix: a built-in type name in a type position (`Dict(String, Int)`, `Set(Int)`, `Console`)
needs no import. The functions of their modules follow 4.2 like any other stdlib module: they
need no import either, written with the prefix when they have no receiver
(`dict::fromList(entries)`, `list::range(1, 4)`) or as a method call (`d.get(key)`,
`xs.length()`). `Dict` and `Set` have no constructors: their values come from `dict` and `set` functions. The last seven
are *capabilities* (4.10): they have no constructors either, no program can build one, and their
methods need no import. The one exception is not a constructor: in a test, the functions of the
`test` module (`test::console`, `test::net`...) make fake capabilities (12.2, decision 0032).

There are no tuples (use records), no `Char` (use `String`), no arrays (use `List`) and no
`null`.

### 3.2 Generics

Type parameters are written in parentheses: `List(Int)`, `Result(User, String)`,
`Option(List(String))`.

Type variables are PascalCase names introduced simply by being used in a signature, with no
`<T>` declaration:

```
pub fn countWhere(xs: List(T), condition: fn(T) -> Bool) -> Int {
  xs.filter(condition).length()
}
```

A PascalCase name in type position is, in this order: a built-in type, the module's own type,
the type of a stdlib module (always available, 4.2), the type of an imported project module, or
a type variable. A type variable cannot have the name of any of the first four, nor of the type
of a project module that is not imported: writing `User` without `import user` is an error, not
a type variable. A private type of another module cannot be written.

Type variables are quantified per declaration: each call of `countWhere` chooses its own `T`.
Inside the function, `T` is any type, so a value of type `T` is only passed around, stored and
compared (3.5). The types of `let`s and lambda parameters are inferred; a lambda gets its
parameter types from where it is written (`users.map(fn(u) { u.name })`), and a `let` has a
single type (a lambda bound by `let` is not generic).

A generic function knows nothing about `T`. Behavior over `T` is received as a function:

```
pub fn render(xs: List(T), show: fn(T) -> String) -> String {
  xs.map(show).join(", ")
}
```

### 3.3 Function types

Written with the same shape as a declaration, without names: `fn(Int) -> Bool`,
`fn(A, B) -> R`, `fn() -> Unit`.

### 3.4 Conversions

- There is no implicit conversion and no cast. Operators never mix types: `1 + 2.0` is an error.
- Every conversion is a function named `to<Target>` or `from<Source>`. There is no `parse`.
- Each conversion between two types exists **exactly once**:
  - in the module of the source type, as `toX`, a method (`n.toString()`, `text.toInt()`);
  - `fromX` only exists when the source module is not yours (`user::fromString`).
- The compiler validates signatures: `toX` takes the module's own type and returns `X`,
  `Option(X)` or `Result(X, E)`; `fromX` takes `X` and returns the module's own type, an
  `Option` of it or a `Result` of it. It is an error for `a::toB` and `b::fromA` to coexist.
- A name made of `to` or `from` and a capital letter is a conversion, so the rest of the name is
  a type: `toUpper` is an error (the function is `uppercase`).
- `fromJson` and `fromResource` are conversions from the stdlib types `Json` and `Resource`:
  `pub fn fromJson(j: Json) -> Result(User, String)` is the only way to build a `User` from a
  document, and it may call `j.decode()` (4.6). They follow the same rule as `fromX`: the
  source module is not yours.
- `toString` is also the conversion that interpolation calls (2.6), so it only takes part in
  interpolation when it returns `String`.
- Rounding functions are operations, not conversions: `float::truncate`, `float::round`,
  `float::floor`, `float::ceiling` return `Int`. There is no `float::toInt`.

### 3.5 Equality and ordering

- `==` and `!=` compare values of the same type structurally. Functions are not comparable:
  using `==` on a function type, or on a type whose values hold functions (a record with a
  function field, `List(fn(Int) -> Int)`), is a compile error.
- Capabilities are not comparable either. A capability is a permission to reach the world, not
  data, so it has no structural equality: `==` and `!=` on a `Console` (or any capability, or a
  type that holds one, such as `Option(Console)` or a record with a `Files` field) is a compile
  error ("a `Console` is a capability, not a value: two capabilities cannot be compared"), and
  so is calling a comparing function with one (`list::has`, a `dict` key, a `set` element,
  `test::equal`, or a generic function of the program, below). To check what was done through
  a capability, compare what it recorded or gave (in a test, `test::output(console)`,
  `files.read(path)`, `test::exitCode(process)`, 12.2), or compare the other data of the type
  that holds it (4.10).
- `Float` has one zero: `-0.0` does not exist as a value, it is `0.0` wherever a float is made
  (literals, arithmetic, `min`, `max`, `string::toFloat`, JSON and YAML numbers), so
  `0.0 == -0.0` is `True`, `compare` says `Equal`, `toString` and `json::serialize` write
  `0.0`, and the two are one key of a `Dict` and one element of a `Set`.
- Generic code may compare values of a type variable: `fn count(xs: List(T), x: T)` may use
  `y == x`. The type variable is then *comparable*, and so is every type variable passed to it
  from other generic functions. Calling such a function with a type that holds functions is a
  compile error at that call. The stdlib functions that compare are marked the same way:
  `list::has`, the keys of `dict` functions that look them up, the elements of `set` functions
  and `test::equal`.
- `<`, `<=`, `>`, `>=` only exist for `Int` and `Float`. To order other types, use the stdlib
  `compare` functions, which return an `Order` (13.2).

---

## 4. Modules and declarations

### 4.1 Files and modules

- Each file is a module. The module name is the file name (camelCase, `.ifx` extension). There
  is no `module` declaration.
- The project root is the folder of the file passed to `inflexible run`.
- Subfolders form paths: `geometry/shape.ifx` is imported as `import geometry::shape`.
- A module has **at most one type**, and that type has the module name in PascalCase
  (`user.ifx` defines `User`). This holds for every file, `main.ifx` and tests included. A module
  may have no type at all.

### 4.2 Imports

```
import geometry::shape
import user
```

- **Stdlib modules need no import** (decision 0028): every module of section 13 is always
  available, so `list::range(1, 10)`, `json::parse(text)` and `float::pi` are written directly,
  and their types (`Date`, `Json`, `Order`...) can be named in any type position. Writing
  `import list` is an error. The `test` module is only available inside `tests/` (12.2).
- `import` is mandatory for every project module whose names are written: functions without a
  receiver, constants and functions passed as values. Method calls (4.3) and constructors in
  patterns (5.4) need no import.
- At the use site only the last segment of the path is written: `shape::circle(1.0)`.
- There is no `import ... as` and no importing of individual names.
- Two imports with the same last segment are an error. A project module cannot have the name of
  a stdlib module, so a prefix such as `list::` always names the stdlib module.
- Circular imports are an error: a module cannot import itself, directly or through others (a
  module may be imported by several others).
- `import user` also makes the type name `User` available, without prefix, in type positions.
- An import that is never used is an error. A module is used when one of its names is written
  with its prefix (`user::new`) or when its type is named in a type position. A method call or a
  constructor in a pattern does not use an import.

### 4.3 How names are written: context decides

| Where you are | How you write it | What is an error |
|---|---|---|
| inside the owning module | `validateAge(x)`, `User(...)`, `maxAge` | `user::validateAge(x)` |
| in any other module | `user::new(...)`, `list::range(1, 4)` | `new(...)` |
| a `pub` constructor in an expression, in another module | `point::Point(x: 1, y: 2)` | `Point(x: 1, y: 2)` |
| a method, anywhere | `u.contact()`, `xs.map(f)` | `user::contact(u)`, `contact(u)` |
| a constructor in a pattern, anywhere | `User(name: n, age: _)`, `Less` | `user::User(...)`, `order::Less` |
| type position, anywhere | `User` | `user::User` |

- `::` separates a module from a name. `.` reads a field or calls a method.
- Prelude constructors (`True`, `Some`, `Ok`...) never take a prefix.
- **Constructors in patterns** (decision 0028) never take a prefix either, in any module: the
  constructor is found from the type of the value the pattern matches, as a method is found from
  its receiver (5.4). In an expression, building a value, a constructor keeps the rule of the
  first two rows: outside its module it takes the prefix, and it can only be used there when it
  is `pub` (4.6).
- **Methods** (decision 0015): a function whose first parameter has the module's own type is
  called on that value, and only that way: `text.trim()`, `xs.filter(isEven).length()`,
  `u.contact()`. This also holds inside its own module. The receiver's type determines the
  module, so a method call needs no `import`.
- A method passed as a value keeps the prefix: `xs.map(int::toString)`.
- A function stored in a field is called the same way: `counter.step(1)`. A method cannot have
  the name of a field of its type.
- A type name means one type in the whole program: a project type cannot have the name of a
  prelude or stdlib type (`Order`, `Entry`...) or of another project type.
- In prose, a function is named with its module: `list::map`, `user::contact`.
- There is no pipe operator (decision 0010).

### 4.4 Visibility

Everything is private to its file unless marked `pub`. `pub` makes the declaration visible to
the whole project. There is no other level.

### 4.5 Order within a file

The compiler requires this order:

1. imports, in alphabetical order of their path;
2. the module's type, if any;
3. constants;
4. functions (in any order among themselves).

### 4.6 Types

```
pub type Shape {
  pub Circle(radius: Float)
  pub Rect(width: Float, height: Float)
}

pub type User {
  User(name: String, age: Int, email: Option(String))
}
```

- A type has one or more constructors, one per line. Records are types with a single
  constructor, and that constructor must have the type's name.
- Fields always have names.
- A type that holds values of any type declares its type variables in parentheses after its
  name, as `Option(T)` does: `pub type Box(T) { pub Box(value: T) }`. Unlike a function
  signature (3.2), a type declaration must list the type variables its fields use.
- **A constructor is private to its module unless it is marked `pub`** (decision 0029). Outside
  the module, fields can be read (`u.age`) and patterns matched, but only a `pub` constructor
  builds or copies a value, with the module prefix: `shape::Circle(radius: 1.0)`,
  `point::Point(..p, x: 3)`. A private constructor is used only inside its module, and the
  other modules get values from the module's functions, such as `user::new`, which validates.
  This guarantees the type's invariants hold forever. `pub` goes on each constructor: a type
  may have some `pub` constructors and some private ones.
- Mark a constructor `pub` when every combination of its fields is a valid value; keep it
  private when the values have invariants to check. Because of this choice, a function whose
  whole body is a constructor of the module's type applied to exactly its parameters, in order
  (`pub fn new(x: Int, y: Int) -> Point { Point(x: x, y: y) }`, or `fn empty() -> Tree { Leaf }`),
  is an error: it is a second way to write the constructor. The help says to mark the
  constructor `pub` and call `point::Point(x: ..., y: ...)` (inside the module: to call the
  constructor directly). A function that checks, converts or fills in a field is not covered.
- Reading a field (`s.radius`) needs every constructor of the type to have it; otherwise the
  value is read in a `match` arm.
- A type with no constructor at all can never be built by a program. The capabilities
  `Console`, `Files`, `Env`, `Clock`, `Random`, `Process` and `Net` (3.1) are such types: only
  the host makes them, and having one is the permission to use it. Writing `Console()` is an
  error that says so. In a test, the test host makes fake capabilities, and a test asks for them
  with the functions of the `test` module (`test::console([])`, 12.2, decision 0032): they are
  functions of the standard library, not constructors, and only `tests/` can use them.

Construction, always with every field named, in the order of the declaration:

```
User(name: "Ana", age: 30, email: None)
```

Writing the fields in another order (`User(age: 30, name: "Ana", email: None)`) is an error
whose help shows them in order. The same holds for a copy with changes and for patterns (5.4).

Another way to build a value inside its module is decoding a document: `j.decode()` and
`r.decode()` are methods of `Json` and `Resource` (4.3) that build a value of any data type
(13.2), and are only allowed inside the module that defines the target type (the top-level
type, after peeling `List`, `Option`, `Dict`, `Pair` and `Entry`). The target type is not the
receiver's: it comes from where the result is used, such as the declared return type of the
function. Writing `json::decode(j)` is the usual error for a method called as a function. Types
of other modules found inside it are read through that module's `pub fromJson` or
`fromResource`, so their validation always runs.

Copy with changes (creates a new value; the original does not change). Only for types with a
single constructor (records): a value of a type with several may be another constructor.

```
User(..u, age: u.age + 1)
```

The changed fields follow the order of the declaration too: `User(..u, name: n, age: a)`.

### 4.7 Functions

```
pub fn area(s: Shape) -> Float {
  ...
}
```

- Types of every parameter and of the return value are mandatory, including `-> Unit`.
- There are no optional parameters, default values, named arguments, variadic arguments or
  overloading.
- Calls are positional: `user::new("Ana", 30, None)`.
- A function whose first parameter has the module's type is a method: `pub fn area(s: Shape)`
  is called `s.area()` (4.3).
- The body is always a block in braces.
- Named functions only exist at the top level of a module; there are no nested named functions.
- A function can be passed as a value (`xs.map(double)`), except the few that the compiler
  resolves before the program runs: `regex::pattern` and `resource::load` take a string literal
  that the compiler checks and replaces with the value, and `decode` takes the type it reads
  from the call. They exist only as calls written where the value is needed, so
  `["a+"].map(regex::pattern)` and `["a.yaml"].map(resource::load)` are compile errors at the
  place they are written (`regex::pattern` takes a string literal that the compiler checks, so
  it cannot be passed as a value), and `json::decode` and `resource::decode` used as a value
  are errors too (`must be called where it is named`). The interpreter still stops with an
  internal error if one of them is ever run by name, as a safety net; no program can reach it.

### 4.8 Lambdas

```
xs.map(fn(x) { x * 2 })
```

- Parameter types are always inferred; annotating them is an error.
- A parameter the lambda does not use is named `_` (`fn(acc, _) { acc + 1 }`); since every unused
  value is an error, there is no other way.
- The body is always a block in braces.
- Lambdas capture variables from the enclosing scope (closures).
- A lambda whose body is only a call that receives the lambda's parameters, all of them,
  unchanged and in the same order, is an error: pass the function directly. This covers a
  function by name (`fn(x) { double(x) }` is `double`, `fn(a, b) { list::range(a, b) }` is
  `list::range`), a local function value, a method called on the first parameter
  (`fn(n) { n.toString() }` is `int::toString`, `fn(a, b) { a.compare(b) }` is `int::compare`)
  and a function stored in a field (`fn(x) { counter.step(x) }` is `counter.step`). It does not
  cover arguments in another order (`fn(a, b) { b.compare(a) }`), extra arguments, a parameter
  named `_`, or a function that is itself a parameter. A method called on a value the lambda
  captures (`fn(line) { console.print(line) }`) is not covered either: a method has no value
  bound to its receiver that could be passed instead (4.3), so the lambda is the one way.

### 4.9 Constants

```
pub let maxAge: Int = 150
```

A top-level `let`, with a mandatory type and a value made only of literals, constructors and
operators over other constants. Literals include lists and strings that interpolate constants;
the other constants may belong to the module, to another module or to the stdlib
(`float::pi`). A call (a method call included), a lambda, a `match`, a field read or a function
used as a value is an error: to compute a value, write a function. The `toString` that
interpolation calls (2.6) is the one call a constant makes, and it is not written:
`pub let limitText: String = "at most {limit}"`.

### 4.10 Entry point

A program starts at `pub fn main`, in the file passed to `inflexible run` (decisions 0027,
0029, 0030 and 0031). `main` returns `Unit`, and its parameters are the capabilities it uses,
and only those:

| Capability | Gives |
|---|---|
| `console: Console` | `print`, `printError`, `readLine` |
| `files: Files` | `read`, `write` |
| `env: Env` | `args`, `variable` |
| `clock: Clock` | `now`, `zone` |
| `random: Random` | `int`, `float` |
| `process: Process` | `setExitCode`, `run` |
| `net: Net` | `send` |

- The capabilities are taken in this order, `Console`, `Files`, `Env`, `Clock`, `Random`,
  `Process`, `Net`, each at most once. A program that prints and reads the clock is
  `pub fn main(console: Console, clock: Clock) -> Unit`; one that only computes is
  `pub fn main() -> Unit`.
- A parameter that is not a capability, a capability taken twice, capabilities out of order and
  a return type other than `Unit` are errors, and the help writes the signature with the right
  parameters. A capability that `main` never uses is an unused parameter (section 1), like any
  other.
- The host gives `main` the capabilities it asks for: in the CLI the real terminal (stdout and
  stderr), file system, environment and clock, random numbers seeded by the operating system,
  other programs of the machine and the network; in the playground a console that writes to the
  output panel (stderr lines styled as errors) and has no input, files kept in memory for the
  run (empty at the start), no arguments or environment variables, the browser's clock, random
  numbers seeded by the browser, no other programs (`process.run` returns an `Err`) and no
  network (`net.send` returns an `Err`).
- A test does not ask the host for capabilities: the test host makes fake ones when the test
  calls `test::console`, `test::files`, `test::env`, `test::clock`, `test::random`,
  `test::process` or `test::net`, with the behavior the test wrote in the arguments (12.2,
  decision 0032). They are the same in the CLI and in the playground, and touch neither the
  terminal, the disk, the environment, the clock nor the network.
- **Exit code.** `main` returns `Unit` and the program always runs to its end: there is no
  function that stops it in the middle. It exits with the last code set with
  `process.setExitCode`, or 0 if none was set. A code outside 0 to 255 is a fatal error (7.3).
  The codes are the program's own: the CLI's codes (1 for compile errors, 2 for a fatal error,
  101 for a bug of inflexible, 12.1) only happen when the program does not run to its end, and
  a fatal error after `setExitCode` still exits with 2. The playground shows "exited with code
  N" after the output when N is not 0.

A capability is the only way to reach anything outside the program: the terminal, files,
environment variables and arguments, the clock, random numbers, the exit code, other programs
and the network. It is an ordinary value of a type with no
constructor (4.6). It is passed down as an ordinary argument, and a lambda captures it like any
other variable:

```
pub fn main(console: Console) -> Unit {
  let names = ["Ana", "Bia"]
  names.each(fn(name) { console.print(greeting(name)) })
}

fn greeting(name: String) -> String {
  "hello, {name}"
}
```

A function that takes no capability cannot print, read a file or ask the time: given the same
arguments it gives the same result. `greeting` above is such a function, and most functions
of a program are. A capability is never data: it cannot be written or read as JSON, no data
type (13.2) can hold one, and it has no equality: two capabilities cannot be compared with `==`
or `!=`, nor passed to a function that compares (3.5).

Convention: when what is printed takes more than one line (formatting, deciding what to print,
reuse), write a function whose first parameter is `console: Console`; when it is a single line in
a short `each` or `map` callback, use a lambda that captures the `console`.

A method has no value of its own to pass (4.3), so `names.each(console.print)` is an error; the
lambda above is the one way to pass the effect on (and it is not a forwarding lambda, 4.8: the
function it calls takes the `console` captured from outside).

---

## 5. Expressions

### 5.1 Blocks

- Everything is an expression. A block is a sequence of lines whose value is the value of the
  **last line**.
- There is no `return`.
- A line that is not the last must be a `let` or an expression of type `Unit`. An intermediate
  line that produces any other value is an error (the value would be discarded).
- Blocks appear in function bodies, lambda bodies and `match` arms. There are no free-standing
  block expressions.

### 5.2 `let`

```
let total = price * quantity
```

- Every binding is immutable. There is no `mut` and no assignment.
- `let` binds a single name; taking values apart is the job of `match`.
- **No shadowing:** a name cannot be bound again in the same function, not even in inner scopes
  (lambdas, `match` arms). A parameter, `let`, lambda parameter or pattern binding cannot have
  the name of one that is in scope where it is bound, nor of a function or constant of its
  module. Names in sibling scopes do not clash: two lambdas side by side, or two arms of a
  `match`, may each bind `x`.

### 5.3 `match`

`match` is the **only** form of branching. There is no `if`, ternary or `switch`.

```
match n {
  0 -> "zero"
  _ -> "other"
}
```

- It must be exhaustive: every value of the subjects is matched by some arm. A `match` that
  misses a case is a compile error that names the missing cases as patterns (`None`,
  `Some(Err(_))`, `[_, .._]`, `Rect(width: _, height: _)`). `Int` and `String` have too
  many values to list, so a `match` on them ends with `_` or a name.
- Every arm must be able to match: an arm whose values are all matched by earlier arms is a
  compile error. This covers a repeated arm, an arm after `_`, and a `_` after arms that
  already match every value (`True`, `False`, `_`).
- **Multiple subjects**, separated by commas:

```
match n % 3, n % 5 {
  0, 0 -> "FizzBuzz"
  0, _ -> "Fizz"
  _, 0 -> "Buzz"
  _, _ -> n.toString()
}
```

- There are no guards (`x if ...`): use multiple subjects.
- Boolean conditions are branched with `match` on `Bool`:

```
match age >= 18 {
  True -> "adult"
  False -> "minor"
}
```

- The body of an arm is an expression or a block. A block is only allowed when it contains at
  least one `let`; a block with a single expression is an error.
- **Redundant nesting is an error:** when every arm of a `match` is a `match` on the same
  expression, and that expression uses nothing bound by the outer pattern, the compiler requires
  a single `match` with multiple subjects. "The same" means written the same, apart from spaces,
  line breaks and parentheses; an arm whose body is a block is not a `match`.

### 5.4 Patterns

| Pattern | Matches |
|---|---|
| `_` | any value, without binding a name |
| `name` | any value, binding it to `name` |
| `42`, `-1`, `"text"` | the literal (Int or String; floats are not patterns) |
| `True`, `None`, `Some(x)`, `Ok(v)`, `Err(e)` | prelude constructors |
| `Circle(radius: r)`, `Less`, `String(value: s)` | a constructor of the type of the value matched |
| `[]`, `[x]`, `[x, y]` | lists of exactly that length |
| `[head, ..tail]`, `[first, .._]` | lists of at least that length |

- A constructor in a pattern is written without a module prefix, inside its module and outside
  it (decision 0028). It is found from the type of the value it matches: the subject of the
  `match`, or for a nested pattern the type of the field or element it sits in. So
  `Some(Circle(radius: r))` on an `Option(Shape)` finds `Circle` in `Shape`, and `String(value:
  s)` means the `Json` case on a `Json` and the `Resource` case on a `Resource`. Writing a prefix
  (`shape::Circle(...)`) is an error, and so is a name that is not a constructor of the type
  matched; the message names the type and lists its constructors. The type must be known where
  the pattern is checked, or later in the same function (a lambda called with a value); when it
  never is, the pattern is an error.
- Constructor patterns list **every** field, always by name and in the order of the declaration
  (4.6). Use `_` to ignore a field: `Rect(width: w, height: _)`; `Rect(height: _, width: w)` is an
  error.
- A name bound by a pattern must be used in its arm; otherwise write `_` (`.._` for a rest).
- Prelude constructors have positional fields: `Some(x)`, `Ok(v)`, `Err(e)`.
- In lists, `..` only appears at the end and is always followed by a name or `_`.
- For exhaustiveness, lists are told apart by length: `[]` and `[first, ..rest]` together match
  every list, and so do `[]`, `[x]` and `[x, y, .._]`.

### 5.5 Operators

| Precedence (high to low) | Operators | Types |
|---|---|---|
| 1 | `not x`, `-x` | Bool / Int, Float |
| 2 | `*` `/` `%` | Int, Float |
| 3 | `+` `-` | Int, Float |
| 4 | `==` `!=` `<` `<=` `>` `>=` | see 3.5 |
| 5 | `and` | Bool |
| 6 | `or` | Bool |

- Logical operators are words: `and`, `or`, `not`. There is no `&&`, `||` or `!`.
- Comparisons do not chain: `a < b < c` is an error.
- Mixing `and` and `or` without parentheses is an error: `(a and b) or c`.
- `not` binds tighter than a comparison, so `not a == b` would mean `(not a) == b`, which reads
  like `not (a == b)` but is not. To keep one reading, `not` followed by a comparison without
  parentheses is an error (as is `not a < b`): write the opposite comparison (`a != b`,
  `a >= b`), `not (a == b)` to negate the result, or `(not a) == b` to compare the result of
  `not`. Both parenthesized forms are valid.
- `/` on `Int` truncates toward zero; `%` takes the sign of the dividend.
- Division or remainder by zero (Int or Float) is a fatal error (section 7.3).
- There is no concatenation operator; strings are built with interpolation.
- There are no user-defined operators.

### 5.6 The `?` operator

```
let text = files.read(path)?
```

- On `Result`: if it is `Err(e)`, the current function returns `Err(e)`; if it is `Ok(x)`, the
  expression evaluates to `x`.
- On `Option`: if it is `None`, the current function returns `None`; if it is `Some(x)`, it
  evaluates to `x`.
- The error type must be exactly the current function's; convert it with `result::mapError`.
- It does not mix `Option` and `Result`; convert with `option::toResult`.
- A lambda is a function of its own: `?` inside it returns from the lambda.
- `?` is the only way to propagate a failure. A `match` arm that only rebuilds the failure it
  matched (`Err(e) -> Err(e)` or `None -> None`) is an error; the compiler suggests `?`. This is
  an arm whose body is `Err(e)` while one of its patterns, for any subject, is `Err(e)` with the
  same name, or whose body is `None` while one of its patterns is `None`.

```
// error: the arm `Err(reason) -> Err(reason)` only propagates the failure; use `?`
match user::new("Ana", 30, None) {
  Ok(u) -> Ok(u.contact())
  Err(reason) -> Err(reason)
}

// ok
let u = user::new("Ana", 30, None)?
Ok(u.contact())
```

### 5.7 Lists

```
let xs = [1, 2, 3]
let ys = [0, ..xs]
```

- All elements have the same type.
- `[x, ..xs]` creates a list with `x` in front. `..` only appears at the end and requires at
  least one element before it.
- There is no `xs[i]` and no `xs[a:b]`: use `xs.at(i)` and `xs.slice(a, b)`.

---

## 6. Repetition

There is no `for`, `while`, `loop`, `break` or `continue`.

- **Recursion**, with guaranteed tail calls: a call in the last position of a function does not
  consume stack, including between different functions (mutual recursion). For the same reason
  it does not appear in the stack trace of a fatal error (7.3).
- **Stdlib functions** for lists:

| To... | Use |
|---|---|
| run an effect for each element | `xs.each(f)` |
| transform each element | `xs.map(f)` |
| keep some elements | `xs.filter(f)` |
| accumulate a result | `xs.fold(initial, fn(acc, x) { ... })` |
| generate a counter | `list::range(start, end)` (exclusive end) |

- `list::map` with a function that returns `Unit` is an error: use `list::each`. The same holds
  for `option::map` and `result::map` (use `match` to run an effect).
- Guideline (not checkable): when the stdlib already offers an operation, use it instead of
  manual recursion.

---

## 7. Errors and absence

### 7.1 Absence: `Option`

Use `Option(T)` when a missing value is normal and there is nothing to explain (`list::at`,
`dict::get`).

### 7.2 Failure: `Result`

Use `Result(T, E)` when something went wrong and there is a reason (`string::toInt`,
`files.read`).

### 7.3 Fatal errors

There are no exceptions, `try`/`catch`, `throw`, `panic`, `todo` or `assert`. Programmers have
no way to abort the program. The runtime aborts, reporting file, line and message, only on:

- division or remainder by zero, of `Int` or `Float`: `division by zero`, `remainder by zero`;
- a `Float` result that is too large or undefined, since `NaN` and `Infinity` do not exist
  (3.1): arithmetic that overflows, or `int::toFloat` of an `Int` beyond the range of floats:
  `float result is too large or undefined`;
- `int::power` with an exponent too large to compute (above 4_294_967_295): `exponent is too
  large`;
- date and time arithmetic whose result leaves years 1 to 9999 (`addDays`, `addMonths`,
  `instant::add`, and the conversions `date::at` and `instant::toDate` at the edges of that
  range): `date out of range: years go from 1 to 9999` (decision 0017). An `Instant` ends before
  the end of year 9999 (13.2), so `date::at` fails for `9999-12-31` at midnight in UTC, and for
  `0001-01-01` at midnight in a zone ahead of UTC; `instant::toDate` fails for
  `0001-01-01T00:00:00Z` in a zone behind UTC, which is a date of year 0;
- a `Zone` whose name the time zone database no longer has, which only happens when the
  database changes while the program runs: `time zone America/Sao_Paulo is no longer available`;
- stack overflow caused by recursion outside tail position: `stack overflow`;
- `random.int` with an end that is not greater than the start: `empty range: random.int(3, 3)
  has no numbers; the end must be greater than the start`;
- `process.setExitCode` with a code outside 0 to 255: `exit code must be between 0 and 255,
  found 256`;
- running out of memory: `out of memory`. Besides the memory of the machine running out, this is
  what `list::range`, `string::padStart` and `string::padEnd` report, before building anything,
  when the result is over a fixed limit: a range of more than 10,000,000 numbers, or padding of
  more than 268,435,456 bytes (256 MiB);
- in the playground, a test of an exercise that takes too many steps (it may never end):
  `the program ran too long (more than N steps); it may never end`;
- in a test, a call to a fake capability that the test did not configure (`random.int` given an
  integer it could never return, and `random.float` given a float outside `0.0` up to but not
  including `1.0`, included), and a builder of the `test` module given the same
  path or variable twice (decision 0032, 12.2):
  `test::net: unexpected request`, followed by the request and what was configured.

Fatal errors cannot be caught. A `match` with no arm for a value is not one of them: it does
not compile (5.3). The interpreter still checks for it as a safety net; if a program ever stops
there, the error is marked internal, because it is a bug in inflexible.

**Stack traces** (decision 0030). A fatal error comes with the calls that led to it, innermost
first, in the CLI (as notes of the error, on stderr), in a failing test and in the playground
(each location a link to its line). As the playground shows it (the CLI writes the same lines
as notes under the error):

```
fatal error: division by zero at main.ifx:14:3
in `perPerson` at main.ifx:14:3
called from `describe` at main.ifx:9:20
called from a lambda in `main` at main.ifx:4:39
called from `main` at main.ifx:4:3
```

- A function is named as it was declared, without its module; a lambda is "a lambda in `f`",
  `f` being the function where it was written; a constant is "the constant `name`".
- A call in tail position (6) does not return to its caller, so it leaves no line: the trace
  shows the calls that are still waiting for a result, not every call that was made.
- Direct recursion shows as one line: "called from `sum` at main.ifx:12:14, repeated 1,999,998
  times". A longer trace keeps its first 20 and last 10 lines, with "... N more calls ..." in
  between.
- An error in `main` itself (or in the test function itself) has no caller and shows no trace.
- The trace is built only when the error happens, from the frames the interpreter already
  keeps; a program that does not fail pays nothing for it.
- `Err` values are not errors of the program (7.2) and carry no trace.

---

## 8. Canonical formatting

Code that is not in canonical form **does not compile**. `inflexible fmt` produces the canonical
form and has no options. The canonical form depends only on the program, never on how it was
laid out: two files that differ only in spaces, indentation, line breaks, blank lines inside
declarations or trailing commas have the same canonical form. The one piece of layout that is
kept is whether a blank line follows a top-level comment, because it decides which declaration
the comment documents (2.2). The reasons behind these rules are in decision 0022.

### 8.1 Characters and lines

- UTF-8 with LF line endings; a non-empty file ends with exactly one line break, and has no blank
  line at its start or end.
- 2-space indentation per level; tabs are forbidden (a tab inside a string is written `\t`).
- No line ends with spaces.
- Lines of at most 100 columns; a column is one Unicode character. The formatter breaks long
  lines as described in 8.4. A line that is still longer in canonical form (a long string, a
  long chain of method calls or of operators, which never break) is an error: give part of it a
  name with `let` (2.6).

### 8.2 Spaces

- One space around binary operators, `=` and `->`: `a + b`, `x == y`, `a and b`,
  `let total = 0`, `fn(Int) -> Bool`, `0 -> "zero"`.
- One space after `,` and `:`, and none before them.
- No space right inside `()`, `[]` or interpolation `{}`; none before the `(` of a call, a
  parameter list or a constructor; none around `.`, `::` and `..`, before `?` or after the unary
  `-`. One space after `not`.
- One space before the `{` that opens a block, a type or a `match`; a block on one line has one
  space inside each brace: `fn(x) { x * 2 }`.
- A comment is `//`, one space and its text (`// text`); an empty comment is `//`.
- Numbers and strings have a single spelling (2.5, 2.6), which the formatter writes again
  unchanged.

### 8.3 Declarations, blocks and blank lines

- Imports, one per line, with no blank line between them.
- Exactly one blank line between top-level declarations: after the imports, and between the
  type, each constant and each function.
- No blank line inside a declaration: not between the lines of a block, the arms of a `match`,
  the constructors of a type or anywhere else.
- The opening brace goes on the line of what it opens: `pub fn f() -> Int {`, `pub type Shape {`,
  `match x {`, `fn(x) {`.
- A type has one constructor per line.
- A function body is always on its own lines, even when it is a single expression.
- `match` arms are always on their own lines, one per line, and so is the block of an arm.
- A lambda body is on one line when it is a single expression that fits and has nothing that
  needs its own lines (a `match`, a comment); otherwise it is on its own lines.

### 8.4 Breaking long lines

A *list* is the arguments of a call, the parameters of a function, the fields of a constructor
declaration, the fields of a constructor value (with its `..base`), the items of a list (with its
`..rest`), and the fields and items of a pattern.

- A list is on one line when it fits, and then it has no trailing comma.
- Otherwise each item goes on its own line, one level deeper and followed by a comma (the
  trailing comma is mandatory), and the closing `)` or `]` goes on its own line, at the
  indentation of the line that opened the list.
- Lines are decided from left to right: a list stays on one line when it fits, counting what
  follows it up to the next place where the line could break; otherwise it breaks, and the
  lists inside it are decided in the same way. A list that contains something on several lines
  (a block of several lines, a `match`, a comment) always breaks.
- **The last argument.** When the last argument of a call is a lambda or a list, and the other
  arguments fit on the line of the call, the call keeps `fn(...) {` or `[` on its line and breaks
  the lambda's body or the list instead of its arguments. This does not apply when an argument
  has a comment.
- Nothing else breaks: type expressions and type parameters, lambda parameters, the subjects of
  a `match`, the patterns of an arm, the value of a prelude constructor (`Some(`, `Ok(` and
  `Err(` stay next to their value, which may break inside), parentheses around an expression,
  operators, `.` and `::`. They may only break inside the lists and blocks they contain.

```
let short = [1, 2, 3]
let long = [
  "a rather long first element",
  "a rather long second element",
  "a rather long third element",
]
let capitals = dict::fromList([
  entry::Entry(key: "France", value: "Paris"),
  entry::Entry(key: "Japan", value: "Tokyo"),
  entry::Entry(key: "Brazil", value: "Brasília"),
])
orders.each(fn(order) {
  let line = describe(order)
  console.print(line)
})
```

### 8.5 Comments

Comments are kept, each on its own line, at the indentation of the code that follows them.

- At the top level, a block of comment lines directly above a declaration stays directly above
  it (it is the declaration's documentation, 2.2); a block followed by a blank line stays
  separated from what follows by one blank line.
- Inside a declaration, a comment goes before a line of a block, a `match` arm, a constructor of
  a type or an item of a list (8.4), or after the last of them, before the `}`, `)` or `]` that
  ends them. A comment anywhere else (inside an expression, between an operator and its operand,
  inside a type) is an error: move it.

### 8.6 How errors are reported

- A file with lexical or syntax errors is not checked for format, and `inflexible fmt` does not
  rewrite it: the formatter never guesses what a broken program means.
- Otherwise every difference from the canonical text is an error at the lines that differ, saying
  what is expected there (indentation, a space, a blank line, a trailing comma, a line break, the
  line length) and how the canonical lines look. At most three differences are reported per
  file; the last one says how many more there are.
- Formatting errors come after the other errors of their file, which matter more.
- `inflexible fmt --check` lists the files that are not canonical, without changing them.

## 9. What does not exist (and what to use)

| Does not exist | Use |
|---|---|
| `if`/`else`, ternary, `switch`, guards | `match` (with multiple subjects) |
| `for`, `while`, `loop`, `break`, `continue` | recursion; `each`/`map`/`filter`/`fold`, `list::range` |
| `return` | the last expression of the block |
| `mut`, assignment, shadowing | a new `let` with another name |
| `null`, `nil`, `undefined` | `Option(T)` |
| exceptions, `try`/`catch`, `throw`, `panic`, `todo`, `assert` | `Result(T, E)` and `?` |
| warnings | errors only |
| tuples | records (`Pair` for what `list::zip` and `list::indexed` return) |
| `Char` | `String` (graphemes) |
| arrays, `Dict`/`Set` literals | `List`, `dict::fromList`, `set::fromList` |
| `xs[i]`, `xs[a:b]` | `xs.at(i)`, `xs.slice(a, b)` |
| `take`, `drop`, `reduce`, `parse`, `first`, `sum` | `list::slice`, `list::fold`, `string::toInt` |
| an inclusive range (`a..=b`, `rangeInclusive`) | `list::range(a, b + 1)` |
| an instant shown in local time (`toLocalString`) | `i.toDate(zone)` and `i.toTime(zone)` |
| pipe `|>` | method calls: `xs.filter(f).length()` |
| `module::f(x)` when `f` takes the module's type first | `x.f()` (rule 4.3) |
| calling any function as a method (`x.f()` for an unrelated `f`) | `module::f(x)` |
| `(x.field)(y)` | `x.field(y)` |
| overloading, optional/default/named/variadic parameters | distinct functions, fixed parameters |
| type annotations on lambdas | inference |
| a lambda that only forwards its arguments | the function itself |
| `regex::pattern`, `resource::load` or `decode` passed as a value (`["a+"].map(regex::pattern)`) | the call written where the value is needed, with its literal (4.7) |
| comparing capabilities (`console == console`, `test::equal(a, b)` on two fakes) | compare what was done through them: `test::output(console)`, `files.read(path)` (3.5, 12.2) |
| a negative zero (`-0.0` as a value different from `0.0`) | there is one zero, `0.0` (3.5) |
| a `match` arm that only propagates a failure (`Err(e) -> Err(e)`, `None -> None`) | `?` |
| constructing or copying a type outside its module with a private constructor | the module's functions |
| a function that only passes its parameters on to a constructor (`point::new(x, y)`) | a `pub` constructor: `point::Point(x: x, y: y)` (4.6) |
| `exit(code)`, `process.exit`, a `main` that returns an exit code | `process.setExitCode(code)`; the program runs to its end (4.10) |
| a shell, `system("cmd args")` | `process.run(command, args)`, without a shell (13.2) |
| `http.get(url)`, `http.post(url, body)`, a request builder, `getJson` | `net.send(request)` with an `httpRequest::HttpRequest` (13.2); JSON with `json::serialize` and `json::parse` |
| an error for a 404 or a 500, redirects followed for you | `Ok(response)`: `match` on `response.status`, and read the `location` header of a 3xx (13.2) |
| `random.choice`, `random.shuffle`, a random range that includes its end | `random.int(start, end)` (end left out) and a few lines of code |
| `System`, `system.console()`, `test::system()` | `main` asks for each capability as a parameter: `main(console: Console)` (4.10); a test builds each one it uses with `test::console`, `test::net` and the others (12.2) |
| a capability as a parameter of a test, a test version of a capability chosen by the runner, mocks with matchers, a function that answers for a fake | `test::console`, `test::files`, `test::env`, `test::clock`, `test::random`, `test::process` and `test::net`, with lists of what the fake gives (12.2, 13.2) |
| `result::isOk`, `pair::new`, `entry::new` | `r.toOption() != None`, `pair::Pair(first: a, second: b)`, `entry::Entry(key: k, value: v)` |
| macros, custom operators, FFI | functions, stdlib modules |
| `import ... as`, importing individual names, own-module prefix | `import module` and rule 4.3 |
| importing a stdlib module, `import a::{b, c}` | stdlib modules are always there; one `import` per project module (4.2) |
| a module prefix on a constructor in a pattern (`order::Less ->`) | `Less ->`: found from the type matched (5.4) |
| `&&`, `||`, `!` | `and`, `or`, `not` |
| `not a == b` without parentheses | `a != b`, `not (a == b)` or `(not a) == b` (5.5) |
| `json::decode(j)`, `resource::decode(r)` | `j.decode()`, `r.decode()` (4.6, 13.2) |
| a regex literal (`/\d+/`), named groups, `$1` in a replacement, flags as arguments (`ignoreCase: True`), `text.split(re)`, `regex::hasMatch`, a pattern built at run time | `regex::pattern("\\d+")` with inline flags `(?i)`, groups read by position, `re.replace(text, f)` with a function, `re.split(text)`, `re.find(text) != None` (13.2) |
| a pattern that is only fixed text (`regex::pattern("abc")`, `^abc`, `abc$`) | `text.has("abc")`, `hasPrefix`, `hasSuffix`, `==`, `split`, `replace` (13.2) |
| concatenation operator, `string::concat` | interpolation, `parts.join(separator)` |
| block comments, end-of-line comments, `///` | `//` on its own line |
| single quotes, multi-line strings | double quotes, `\n`, `resource::load` |
| hexadecimal, binary, scientific notation, `1.`, `.5` | canonical decimal |
| `true`/`false`, `()` | `True`/`False`, `Unit` |
| `snake_case`, uppercase acronyms | camelCase, PascalCase |
| generic `toString` | `int::toString`, `user::toString`...; interpolation calls the one of the value's module (2.6) |
| `"{n.toString()}"`, `"{x.toString()} items"` | `n.toString()`, `"{x} items"` (2.6) |
| traits, interfaces, type classes | passing functions as arguments |
| tabs, unformatted code | `inflexible fmt` |

---

## 10. Grammar (EBNF)

Notation: `{ x }` repeats zero or more times, `[ x ]` is optional, `|` separates alternatives,
`NL` is a newline. Semantic rules (types, names, exhaustiveness, formatting) are not part of the
grammar and are described in the previous sections.

### 10.1 Lexical

```ebnf
lower        = "a" … "z" ;
upper        = "A" … "Z" ;
digit        = "0" … "9" ;
nonZero      = "1" … "9" ;

lowerIdent   = lower { lower | upper | digit } ;        (* no two consecutive uppercase *)
upperIdent   = upper { lower | upper | digit } ;        (* no two consecutive uppercase *)

intLit       = "0"
             | nonZero [ digit [ digit [ digit ] ] ]                    (* 1 to 4 digits *)
             | nonZero digit [ digit ] group { group }                   (* 5 or more digits *)
             | nonZero group group { group } ;
group        = "_" digit digit digit ;
floatLit     = intLit "." ( "0" | { digit } nonZero ) ;

stringLit    = '"' { stringChar | escape | interpolation } '"' ;
escape       = "\" ( "n" | "t" | '"' | "\" | "{" ) ;
interpolation = "{" expr "}" ;
stringChar   = (* any character except '"', "\", "{" and newline *) ;

comment      = "//" { (* any character except newline *) } NL ;
```

### 10.2 Module and declarations

```ebnf
module       = { import } [ typeDecl ] { constDecl } { fnDecl } ;

import       = "import" lowerIdent { "::" lowerIdent } NL ;

typeDecl     = [ "pub" ] "type" upperIdent [ typeParams ] "{" NL constructor { constructor } "}" NL ;
typeParams   = "(" upperIdent { "," upperIdent } ")" ;
constructor  = [ "pub" ] upperIdent [ "(" fieldDecl { "," fieldDecl } [ "," ] ")" ] NL ;
fieldDecl    = lowerIdent ":" type ;

constDecl    = [ "pub" ] "let" lowerIdent ":" type "=" expr NL ;

fnDecl       = [ "pub" ] "fn" lowerIdent "(" [ param { "," param } [ "," ] ] ")" "->" type block NL ;
param        = lowerIdent ":" type ;

type         = upperIdent [ "(" type { "," type } ")" ]
             | "fn" "(" [ type { "," type } ] ")" "->" type ;
```

### 10.3 Blocks and expressions

```ebnf
block        = "{" expr "}"                                  (* one line: a single expression *)
             | "{" NL { line NL } expr NL "}" ;
line         = letLine | expr ;
letLine      = "let" lowerIdent "=" expr ;

expr         = logic ;
logic        = comparison ( { "and" comparison } | { "or" comparison } ) ;
comparison   = additive [ compareOp additive ] ;
compareOp    = "==" | "!=" | "<" | "<=" | ">" | ">=" ;
additive     = multiplicative { ( "+" | "-" ) multiplicative } ;
multiplicative = unary { ( "*" | "/" | "%" ) unary } ;
unary        = ( "not" | "-" ) unary | postfix ;
postfix      = primary { callArgs | "." lowerIdent | "?" } ;   (* "." name callArgs: a method call *)
callArgs     = "(" [ expr { "," expr } [ "," ] ] ")" ;

primary      = intLit | floatLit | stringLit
             | lowerIdent                                   (* local value or own-module name *)
             | lowerIdent "::" lowerIdent                   (* function or constant of another module *)
             | constructorExpr
             | listExpr
             | lambda
             | matchExpr
             | "(" expr ")" ;

constructorExpr = [ lowerIdent "::" ] upperIdent [ "(" constructorArgs ")" ] ;
constructorArgs = ".." expr { "," fieldArg } [ "," ]
                | fieldArg { "," fieldArg } [ "," ]
                | expr ;                                     (* prelude constructors: Some(x) *)
fieldArg     = lowerIdent ":" expr ;

listExpr     = "[" [ expr { "," expr } [ "," ".." expr ] [ "," ] ] "]" ;

lambda       = "fn" "(" [ lambdaParam { "," lambdaParam } ] ")" block ;
lambdaParam  = lowerIdent | "_" ;

matchExpr    = "match" expr { "," expr } "{" NL arm { arm } "}" ;
arm          = pattern { "," pattern } "->" ( expr | block ) NL ;
```

### 10.4 Patterns

```ebnf
pattern      = "_"
             | lowerIdent
             | [ "-" ] intLit
             | stringLit                                     (* no interpolation *)
             | upperIdent [ "(" patternArgs ")" ]            (* no module prefix, 5.4 *)
             | "[" [ pattern { "," pattern } [ "," ".." ( lowerIdent | "_" ) ] ] "]" ;
patternArgs  = fieldPattern { "," fieldPattern } [ "," ]
             | pattern ;                                     (* prelude constructors *)
fieldPattern = lowerIdent ":" pattern ;
```

---

## 11. Examples

### 11.1 Fibonacci

```
// fib.ifx
pub fn main(console: Console) -> Unit {
  console.print(fib(10).toString())
}

// Computes the n-th Fibonacci number.
pub fn fib(n: Int) -> Int {
  fibStep(n, 0, 1)
}

fn fibStep(n: Int, a: Int, b: Int) -> Int {
  match n {
    0 -> a
    _ -> fibStep(n - 1, b, a + b)
  }
}
```

### 11.2 FizzBuzz

```
// fizzBuzz.ifx
pub fn main(console: Console) -> Unit {
  list::range(1, 16).each(fn(n) { console.print(fizzBuzz(n)) })
}

fn fizzBuzz(n: Int) -> String {
  match n % 3, n % 5 {
    0, 0 -> "FizzBuzz"
    0, _ -> "Fizz"
    _, 0 -> "Buzz"
    _, _ -> n.toString()
  }
}
```

### 11.3 A type with invariants, `Option` and error handling

```
// user.ifx
pub type User {
  User(name: String, age: Int, email: Option(String))
}

pub let maxAge: Int = 150

// Creates a user, validating name and age. The email is optional.
pub fn new(name: String, age: Int, email: Option(String)) -> Result(User, String) {
  let validName = validateName(name)?
  let validAge = validateAge(age)?
  Ok(User(name: validName, age: validAge, email: email))
}

// Reads a user in the format "name;age" or "name;age;email".
pub fn fromString(text: String) -> Result(User, String) {
  let parts = text.split(";")
  let name = parts.at(0).toResult("missing name")?
  let ageText = parts.at(1).toResult("missing age")?
  let age = ageText.toInt().mapError(fn(e) { "invalid age: {e}" })?
  new(name, age, parts.at(2))
}

// Tells whether the user is an adult.
pub fn isAdult(u: User) -> Bool {
  u.age >= 18
}

// Returns the email, or a notice when the user has none.
pub fn contact(u: User) -> String {
  match u.email {
    Some(address) -> address
    None -> "{u.name} has no email"
  }
}

fn validateName(name: String) -> Result(String, String) {
  match name.isEmpty() {
    True -> Err("empty name")
    False -> Ok(name)
  }
}

fn validateAge(age: Int) -> Result(Int, String) {
  match age < 0, age > maxAge {
    True, _ -> Err("negative age")
    _, True -> Err("age above maximum")
    _, _ -> Ok(age)
  }
}
```

```
// main.ifx
import user

pub fn main(console: Console) -> Unit {
  let inputs = ["Ana;30;ana@email.com", "Bia;25", "Caio;abc", ";40"]
  inputs.each(fn(line) { handle(console, line) })
}

fn handle(console: Console, line: String) -> Unit {
  match user::fromString(line) {
    Ok(u) -> console.print(u.contact())
    Err(reason) -> console.print("error: {reason}")
  }
}
```

Expected output:

```
ana@email.com
Bia has no email
error: invalid age: ...
error: empty name
```

### 11.4 Sum types and patterns outside the module

```
// shape.ifx
// Any radius or size makes a shape, so the constructors are `pub`.
pub type Shape {
  pub Circle(radius: Float)
  pub Rect(width: Float, height: Float)
}

pub fn area(s: Shape) -> Float {
  match s {
    Circle(radius: r) -> float::pi * r * r
    Rect(width: w, height: h) -> w * h
  }
}
```

```
// shapes.ifx
import shape

pub fn main(console: Console) -> Unit {
  let shapes = [shape::Circle(radius: 1.0), shape::Rect(width: 2.0, height: 3.0)]
  let total = shapes.fold(0.0, fn(acc, s) { acc + s.area() })
  shapes.each(fn(s) { console.print(name(s)) })
  console.print("total area: {total}")
}

fn name(s: Shape) -> String {
  match s {
    Circle(radius: _) -> "circle"
    Rect(width: _, height: _) -> "rectangle"
  }
}
```

### 11.5 Tests

```
// tests/userTest.ifx
import user

pub fn createsValidUser() -> Result(Unit, String) {
  let u = user::new("Ana", 30, None)?
  test::equal(u.contact(), "Ana has no email")
}

pub fn rejectsNegativeAge() -> Result(Unit, String) {
  test::equal(user::new("Ana", -1, None), Err("negative age"))
}
```

---

## 12. Tooling

### 12.1 CLI

| Command | Purpose |
|---|---|
| `inflexible run file.ifx [args...]` | compiles and runs `main`; `env.args()` returns the arguments; the file needs a `pub fn main` (4.10), and without one it is a compile error (`check` accepts such a file as a library module) |
| `inflexible check [path]` | only compiles and reports errors; a folder is a whole project |
| `inflexible fmt [--check] [path]` | rewrites files in canonical form; `--check` only lists those that are not |
| `inflexible test [project]` | runs the tests in `tests/` |
| `inflexible --version` (`-V`) | prints the version |
| `inflexible --help` (`-h`) | prints the usage (each command with one line, and the exit codes) on stdout, with exit code 0; with no arguments the CLI prints the version |
| `inflexible debug tokens file.ifx`, `inflexible debug ast file.ifx` | print the tokens or the syntax tree of a file |

Exit codes: 0 success; 1 compile errors, failed tests, files that are not canonical or that `fmt`
cannot format (syntax errors); 2 a fatal runtime error, reported on stderr with its stack trace
(7.3); 101 a bug of inflexible. A program that runs to its end exits with the code it set with
`process.setExitCode` (4.10), 0 by default.

### 12.2 Tests

- They live in `tests/`, mirroring the project: the test for `geometry/shape.ifx` is
  `tests/geometry/shapeTest.ifx`.
- Every `pub fn` in a test file is a test: `pub fn name() -> Result(Unit, String)`, with no
  parameters at all. A parameter is an error, and for a capability (`Console`, `Files`...) the
  help names the function that builds it (`test::console([])`, decision 0032). Functions without
  `pub` are helpers and may take capabilities like any function; the tests hand them the fakes.
- The only assertion is `test::equal(actual, expected) -> Result(Unit, String)`. The rest of the
  `test` module builds fake capabilities and reads them (below, 13.2). Like every stdlib module,
  `test` needs no import, and only the files inside `tests/` can use it.
- Tests only see the public API of modules, and rule 4.6 applies: they construct values of
  other modules only through `pub` constructors and the modules' functions.
- `inflexible test` runs tests in alphabetical order of file and function, isolated from each
  other. Only the runner can display values of any type, to show "expected" and "actual".
- **Fakes** (decision 0032). A test builds each capability it uses with one function of the
  `test` module, and nothing is pre-configured: what a fake receives and gives is what the test
  wrote in the arguments, as lists of values. `test::console(input)` makes a `Console` that reads
  the lines of `input`, then `None`; `test::files`, `test::env`, `test::clock`, `test::random`,
  `test::process` and `test::net` do the same for the other capabilities (13.2). The result is a
  value of the capability's own type, so the code under test takes it as a parameter exactly as
  it does for `main` and cannot tell it from the real one. The test reads what the code did with
  the same values: `test::output(console)` and `test::errorOutput(console)` give the lines
  printed (the two streams apart), `files.read(path)` what was written, and
  `test::exitCode(process)` the last code set.
- A call that the test did not configure is a fatal error of the test, shown with its stack
  trace: `net.send` with a request that is not in the list (or no longer: each entry answers
  one request, in order), `process.run` with a command that is not in the list, `random.int` or
  `random.float` after the numbers ran out, an integer that the range asked of `random.int`
  could never give, a float outside `0.0` (included) to `1.0` (not included) handed out by
  `random.float`, and two entries with the same path or variable name. The message names the
  call and lists what was configured. A `Net` or `Process` entry that was never matched, and a
  `Random` number never handed out, fail a test that returned `Ok`; lines of console input,
  files, variables and the clock may go unused. What a fake does not configure by omission
  (a file that does not exist: an `Err`; a variable that is not set: `None`; the end of the
  input: `None`) is not a failure.
- The state of a fake (lines printed, files written, entries used, numbers handed out, exit
  code) lives in the test host and is dropped when the test ends, so a fake is new in every test
  and no test sees another's; every call of a builder makes a new fake. The fakes behave the same
  in the CLI and in the playground and touch neither the terminal, the disk, the environment,
  the clock nor the network, so a test gives the same result on every machine. A check of the
  real host is not a test of the language. A test that stops with a fatal error shows the error
  with its stack trace.

```
// tests/reportTest.ifx
import report

pub fn printsTheTotal() -> Result(Unit, String) {
  let console = test::console([])
  report::printTotal(console, [1, 2])
  test::equal(test::output(console), ["total: 3"])
}

pub fn datesComeFromTheClock() -> Result(Unit, String) {
  let clock = test::clock(instant::fromString("2024-03-01T12:00:00Z")?, zone::utc)
  test::equal(clock.now().toString(), "2024-03-01T12:00:00Z")
}
```

- A function that takes a capability is tested by building the fake in the test and passing it
  on, and a pure function is tested with no fake at all (decision 0027). The `testing/fakes`
  example shows a function that calls an API, tested with a 200, an error status and a failed
  connection.

---

## 13. Standard library (v1)

### 13.1 Conventions

1. The main data is the first argument, so the function is a method: `xs.map(f)`,
   `d.get(key)` (4.3).
2. A function argument comes last.
3. Predicates start with `is` (a property of the value) or `has` (membership).
4. One name per concept across all modules: `length`, `isEmpty`, `has`, `insert`, `remove`,
   `withDefault`, `compare`. Never `size`, `count`, `contains`, `push`, `delete`, `unwrapOr`.
   `add` is only the addition of time values (`instant::add`, `duration::add`, and the
   `addDays` and `addMonths` of `date`); a collection gets a value with `insert`.
5. Normal absence returns `Option`; failure with a reason returns `Result`.
6. Conversions follow rule 3.4.
7. A function that is a simple combination of others may be in the standard library, but only
   by a decision of its own, with one name (rule 4). The rule of one way is about constructs
   and types (no `for`, no `while`, one integer type, one list type), not about helper
   functions. Until a decision adds them there is no `list::first`, `list::sum`, `list::any`,
   `option::isNone` or `option::isSome` (which is `o != None`), no `result::isOk` (which is
   `r.toOption() != None`) and no `result::withDefault` (which is
   `r.toOption().withDefault(d)`).
   A module has the functions of its own type. A `Queue` or a `Stack` may be a type of its own
   built on a `List`, with its functions (`enqueue`, `dequeue`) in its own module, but the
   functions of a queue are never added to `List`.
8. No function that only passes its parameters on to a constructor (4.6): a type whose values
   need no checking has `pub` constructors (`Order`, `Weekday`, `Pair`, `Entry`), and one whose
   values do keeps them private and offers functions that check (`Date`, `Time`, `Zone`...).

### 13.2 Modules

Tables list every function with all its parameters. A function whose first parameter has the
module's type is a method and is called on that value: `split` is `(s: String, separator:
String)`, written `s.split(",")`. The others take the prefix: `list::range(1, 4)`.

**`int`**

| Function | Signature |
|---|---|
| `toString` | `(n: Int) -> String` |
| `toFloat` | `(n: Int) -> Float` |
| `absolute` | `(n: Int) -> Int` |
| `min` / `max` | `(a: Int, b: Int) -> Int` |
| `power` | `(base: Int, exponent: Int) -> Result(Int, String)` (error if `exponent < 0`) |
| `compare` | `(a: Int, b: Int) -> Order` |

**`float`**

| Function | Signature |
|---|---|
| `pi` | `Float` constant |
| `toString` | `(x: Float) -> String` |
| `truncate` / `round` / `floor` / `ceiling` | `(x: Float) -> Int` |
| `absolute` | `(x: Float) -> Float` |
| `min` / `max` | `(a: Float, b: Float) -> Float` |
| `squareRoot` | `(x: Float) -> Result(Float, String)` (error if `x < 0.0`) |
| `compare` | `(a: Float, b: Float) -> Order` |

**`string`** (positions and lengths count graphemes)

| Function | Signature |
|---|---|
| `length` | `(s: String) -> Int` |
| `isEmpty` | `(s: String) -> Bool` |
| `has` | `(s: String, part: String) -> Bool` |
| `hasPrefix` / `hasSuffix` | `(s: String, part: String) -> Bool` |
| `graphemes` | `(s: String) -> List(String)` |
| `at` | `(s: String, index: Int) -> Option(String)` |
| `slice` | `(s: String, start: Int, end: Int) -> String` (same rules as `list::slice`) |
| `split` | `(s: String, separator: String) -> List(String)` (`"".split(",")` is a list with one empty string; with an empty separator, the graphemes of `s`) |
| `trim` | `(s: String) -> String` |
| `uppercase` / `lowercase` | `(s: String) -> String` |
| `replace` | `(s: String, old: String, new: String) -> String` |
| `padStart` / `padEnd` | `(s: String, length: Int, fill: String) -> String` (adds `fill` at the start or the end until `s` has `length` graphemes: `fill` repeats and is cut to the graphemes missing, so `"7".padStart(3, "ab")` is `ab7`; `s` is returned unchanged when it already has `length` graphemes or more, or when `fill` is empty; more than 268,435,456 bytes of padding is the fatal error `out of memory`, 7.3) |
| `toInt` | `(s: String) -> Result(Int, String)` |
| `toFloat` | `(s: String) -> Result(Float, String)` |
| `compare` | `(a: String, b: String) -> Order` (by code point, so `"B"` comes before `"a"`; not by locale) |

**`regex`**: regular expressions (decision 0036). Defines `type Regex { Regex(source: String) }`
with a private constructor, so a `Regex` only exists if its text was checked. Positions count
graphemes, like `string`.

| Function | Signature |
|---|---|
| `pattern` | `(text: String) -> Regex` (a string literal, checked at compile time) |
| `find` | `(re: Regex, text: String) -> Option(RegexMatch)` (the first match) |
| `findAll` | `(re: Regex, text: String) -> List(RegexMatch)` (every match, left to right, not overlapping) |
| `replace` | `(re: Regex, text: String, f: fn(RegexMatch) -> String) -> String` (every match replaced by what `f` returns) |
| `split` | `(re: Regex, text: String) -> List(String)` (the pieces between matches, one before the first and one after the last) |

`regex::pattern` is the one way to build a `Regex`. Its argument must be a string literal with no
interpolation: the compiler checks the pattern and embeds the value, as `resource::load` does, so
the call cannot fail at run time and returns a `Regex`, not a `Result`. A wrong pattern is a
compile error whose caret points inside the pattern. A pattern that is only fixed text, with at
most `^` (or `\A`) before it and `$` (or `\z`) after it, is an error too: the `string` functions
do that (`has`, `hasPrefix`, `hasSuffix`, `==`, `split`, `replace`), as a lambda that only
forwards its arguments is an error and the function is the way. A pattern that is not in the source (read from
a file, typed by a person, put together with an interpolation) is not part of the language yet. A
pattern used in several places is written once in a function with no parameters (a constant
cannot call a function, 4.9). For the same reason `regex::pattern` cannot be passed as a value
(`["a+"].map(regex::pattern)` is a compile error, 4.7): it is only written as a call with its
literal.

The notation is the one of the Rust `regex` crate: classes (`[a-z]`, `\d`, `\w`, `\s`, `\p{L}`),
groups, alternation, greedy and lazy repetition, anchors (`^`, `$`, `\b`, `\A`, `\z`) and inline
flags (`(?i)`, `(?m)`, `(?s)`, `(?x)`), matched in time proportional to the text. There are no
backreferences, no look-around and no named groups (a group is read by its number), and Unicode
properties are limited to the general categories (`\p{Lu}`, not `\p{Greek}`): a pattern that
uses them is a compile error. Unicode is on, so `\d` matches `٣` too (`[0-9]` does not), and
`$` does not match before a final `\n`. A pattern is searched anywhere in the text: the whole
text is `^...$`. The compiled pattern is limited to 1 MiB and groups to 250 levels of nesting
(`\w{100}` is too large). Inside a string literal the backslashes are doubled (2.6).

A match is only accepted when it starts and ends on a grapheme boundary, so `e` is not found in
an `é` written as `e` and an accent. After an empty match the search goes on one grapheme; an
empty match right after a non-empty one is not reported (`a*` on `baaac` matches at 0, at 1 to 4
and at 5). A `Regex` compares by its text (`\d` and `[0-9]` are different values), has no
`toString` (write `re.source`) and is not a data type. It is pure and asks for no capability.

**`regexMatch`**: defines `type RegexMatch { pub RegexMatch(text: String, start: Int, end: Int,
groups: List(Option(String))) }`, what `find` and `findAll` return. `text` is the matched text,
`start` and `end` are positions in graphemes with an exclusive end (`text.slice(m.start, m.end)`
is `m.text`), and `groups` has one entry for each `(...)` of the pattern in the order of the
opening parentheses, group 0 left out: `None` when the group did not take part
(`(a)|(b)` on `b` is `[None, Some("b")]`). Groups are read by position in a `match`:
`[Some(year), Some(month), Some(day)] -> ...`. It has no functions. The module is not called
`match` because its type has the module's name (4.1) and `match` is a keyword, so the type is
`RegexMatch`.

**`list`**

| Function | Signature |
|---|---|
| `length` | `(xs: List(T)) -> Int` |
| `isEmpty` | `(xs: List(T)) -> Bool` |
| `has` | `(xs: List(T), x: T) -> Bool` |
| `at` | `(xs: List(T), index: Int) -> Option(T)` |
| `update` | `(xs: List(T), index: Int, x: T) -> Option(List(T))` |
| `slice` | `(xs: List(T), start: Int, end: Int) -> List(T)` (exclusive end; clamps to bounds; negative counts as 0) |
| `append` | `(xs: List(T), ys: List(T)) -> List(T)` |
| `flatten` | `(xss: List(List(T))) -> List(T)` |
| `reverse` | `(xs: List(T)) -> List(T)` |
| `join` | `(parts: List(String), separator: String) -> String` |
| `range` | `(start: Int, end: Int) -> List(Int)` (exclusive end; a range of more than 10,000,000 numbers is the fatal error `out of memory`, 7.3) |
| `zip` | `(xs: List(T), ys: List(U)) -> List(Pair(T, U))` (stops at the end of the shorter list) |
| `indexed` | `(xs: List(T)) -> List(Pair(Int, T))` (each element with its index, from 0) |
| `each` | `(xs: List(T), f: fn(T) -> Unit) -> Unit` |
| `map` | `(xs: List(T), f: fn(T) -> U) -> List(U)` (`U` cannot be `Unit`) |
| `filter` | `(xs: List(T), f: fn(T) -> Bool) -> List(T)` |
| `find` | `(xs: List(T), f: fn(T) -> Bool) -> Option(T)` |
| `takeWhile` / `dropWhile` | `(xs: List(T), f: fn(T) -> Bool) -> List(T)` (the elements before the first one for which `f` is `False` / that element and the ones after it; `f` is not called past it) |
| `fold` | `(xs: List(T), initial: A, f: fn(A, T) -> A) -> A` |
| `sort` | `(xs: List(T), compare: fn(T, T) -> Order) -> List(T)` |

**`option`**

| Function | Signature |
|---|---|
| `map` | `(o: Option(T), f: fn(T) -> U) -> Option(U)` |
| `withDefault` | `(o: Option(T), default: T) -> T` |
| `toResult` | `(o: Option(T), error: E) -> Result(T, E)` |

**`result`**

| Function | Signature |
|---|---|
| `map` | `(r: Result(T, E), f: fn(T) -> U) -> Result(U, E)` |
| `mapError` | `(r: Result(T, E), f: fn(E) -> F) -> Result(T, F)` |
| `toOption` | `(r: Result(T, E)) -> Option(T)` |

**`order`**: defines `type Order { pub Less pub Equal pub Greater }`, used by `compare` and
`list::sort`. The constructors are `pub`: a compare function of your own returns `order::Less`.

**`entry`**: defines `type Entry(K, V) { pub Entry(key: K, value: V) }`, used by `dict`, and
built as `entry::Entry(key: k, value: v)`.

**`pair`**: defines `type Pair(A, B) { pub Pair(first: A, second: B) }`, used by `list::zip` and
`list::indexed`, and built as `pair::Pair(first: a, second: b)`.

**`dict`**

| Function | Signature |
|---|---|
| `empty` | `() -> Dict(K, V)` |
| `fromList` / `toList` | `(entries: List(Entry(K, V))) -> Dict(K, V)` / `(d: Dict(K, V)) -> List(Entry(K, V))` (`toList` is sorted by key) |
| `get` | `(d: Dict(K, V), key: K) -> Option(V)` |
| `has` | `(d: Dict(K, V), key: K) -> Bool` |
| `insert` | `(d: Dict(K, V), key: K, value: V) -> Dict(K, V)` |
| `remove` | `(d: Dict(K, V), key: K) -> Dict(K, V)` |
| `keys` / `values` | `(d: Dict(K, V)) -> List(K)` / `List(V)` (in the order of the keys, as `toList`: a dict is sorted by key) |
| `length` / `isEmpty` | `(d: Dict(K, V)) -> Int` / `Bool` |

**`set`**

| Function | Signature |
|---|---|
| `empty` | `() -> Set(T)` |
| `fromList` / `toList` | `(xs: List(T)) -> Set(T)` / `(s: Set(T)) -> List(T)` (`toList` is sorted, and has no repeated element) |
| `has` | `(s: Set(T), x: T) -> Bool` |
| `insert` / `remove` | `(s: Set(T), x: T) -> Set(T)` |
| `union` / `intersection` / `difference` | `(a: Set(T), b: Set(T)) -> Set(T)` |
| `length` / `isEmpty` | `(s: Set(T)) -> Int` / `Bool` |

**Dates and times** (decision 0017). One type per concept: `Instant` (a point on the timeline),
`Date` (a calendar date, no zone), `Time` (a time of day, no date), `Duration` (an exact amount of
time), `Zone` (an IANA time zone) and `Weekday`. There is no `DateTime`: every conversion between
the timeline and the calendar takes a `Zone`, and there is no implicit local zone
(`clock.zone()` returns the machine's). Fields can be read and matched anywhere; values are only
built by the functions below, which validate them (4.6). The calendar is the proleptic Gregorian
one, years 1 to 9999, without leap seconds. Text is ISO 8601 only. An `Instant` goes from
`0001-01-01T00:00:00Z` to `9999-12-30T22:00:00.999999999Z` (the end of the timestamps of the
implementation, which is still a date of year 9999 in every zone); an instant outside that range is
not valid text for `instant::fromString` and is the fatal error below for `instant::add`. A
`Date` goes from `0001-01-01` to `9999-12-31`.

**`instant`**: defines `type Instant { Instant(nanoseconds: Int) }`, nanoseconds since
1970-01-01T00:00:00Z.

| Function | Signature |
|---|---|
| `fromString` / `toString` | `(text: String) -> Result(Instant, String)` / `(i: Instant) -> String` (`2026-12-30T12:05:00Z`: UTC, with a fraction of a second only when there is one; `fromString` also reads an offset, `2026-12-30T10:05:00-03:00`) |
| `add` | `(i: Instant, d: Duration) -> Instant` |
| `until` | `(i: Instant, other: Instant) -> Duration` (negative when `other` comes first) |
| `toDate` | `(i: Instant, zone: Zone) -> Date` |
| `toTime` | `(i: Instant, zone: Zone) -> Time` |
| `compare` | `(a: Instant, b: Instant) -> Order` |

**`date`**: defines `type Date { Date(year: Int, month: Int, day: Int) }`, with `month` from 1
to 12.

| Function | Signature |
|---|---|
| `new` | `(year: Int, month: Int, day: Int) -> Result(Date, String)` (`month must be between 1 and 12, found 13`) |
| `fromString` / `toString` | `(text: String) -> Result(Date, String)` / `(d: Date) -> String` (`2026-12-30`) |
| `addDays` | `(d: Date, days: Int) -> Date` |
| `addMonths` | `(d: Date, months: Int) -> Date` (clamps to the last day of the month: January 31 plus one month is February 28, or 29 in a leap year) |
| `daysUntil` | `(d: Date, other: Date) -> Int` (negative when `other` comes first) |
| `weekday` | `(d: Date) -> Weekday` |
| `at` | `(d: Date, t: Time, zone: Zone) -> Instant` (a local time skipped by a daylight saving change moves forward by the length of the gap; one that happens twice is the earlier) |
| `compare` | `(a: Date, b: Date) -> Order` |

**`time`**: defines `type Time { Time(hour: Int, minute: Int, second: Int, nanosecond: Int) }`.

| Function | Signature |
|---|---|
| `new` | `(hour: Int, minute: Int, second: Int) -> Result(Time, String)` (`nanosecond` is 0) |
| `fromString` / `toString` | `(text: String) -> Result(Time, String)` / `(t: Time) -> String` (`09:30:00`, `09:30:00.25`) |
| `compare` | `(a: Time, b: Time) -> Order` |

**`duration`**: defines `type Duration { Duration(nanoseconds: Int) }`. There is no
`duration::days`: a calendar day is not always 24 hours, so days belong to `Date`.

| Function | Signature |
|---|---|
| `milliseconds` / `seconds` / `minutes` / `hours` | `(n: Int) -> Duration` |
| `toString` | `(d: Duration) -> String` (hours are the largest unit: `PT1H30M`, `PT36H`, `PT0.5S`, `-PT2M`) |
| `add` | `(a: Duration, b: Duration) -> Duration` |
| `compare` | `(a: Duration, b: Duration) -> Order` |

**`zone`**: defines `type Zone { Zone(name: String) }`.

| Function | Signature |
|---|---|
| `utc` | `Zone` constant |
| `fromString` | `(name: String) -> Result(Zone, String)` (a name of the IANA time zone database, such as `America/Sao_Paulo`, written exactly as the database does: `america/sao_paulo` is an `Err` that names the right spelling) |

**`weekday`**: defines `type Weekday { pub Monday pub Tuesday ... pub Sunday }` (the seven days,
from Monday), returned by `date::weekday`; the constructors are `pub`, so `weekday::Monday` is
written in any module.

| Function | Signature |
|---|---|
| `toString` | `(w: Weekday) -> String` (the name of the constructor: `Monday`) |

**The capabilities** (decisions 0027, 0029, 0030 and 0031): `Console`, `Files`, `Env`, `Clock`,
`Random`, `Process` and `Net` are prelude types (3.1) with no constructors, which `main` asks
for as parameters (4.10) and a test builds as fakes with the `test` module (12.2, below). Their
methods need no import and are called on a value (`console.print(text)`); each table below is
the module that holds them, and its name is reserved like any stdlib module. They go through
the host, which is the real terminal, file system and network in the CLI, and, in the
playground, an in-memory one with the browser's clock (below); a fake capability of a test
never reaches the host.

**`console`**: the methods of `Console`.

| Function | Signature |
|---|---|
| `print` | `(c: Console, text: String) -> Unit` (writes to stdout; always ends with a newline) |
| `printError` | `(c: Console, text: String) -> Unit` (writes to stderr; always ends with a newline) |
| `readLine` | `(c: Console) -> Option(String)` (`None` at end of input; the line comes without its line break, `\n` or `\r\n`) |

**`files`**: the methods of `Files`.

| Function | Signature |
|---|---|
| `read` | `(f: Files, path: String) -> Result(String, String)` |
| `write` | `(f: Files, path: String, content: String) -> Result(Unit, String)` |

**`env`**: the methods of `Env`.

| Function | Signature |
|---|---|
| `args` | `(e: Env) -> List(String)` |
| `variable` | `(e: Env, name: String) -> Option(String)` |

**`clock`**: the methods of `Clock`: reading the clock, through the host. A test builds its own
with `test::clock(now, zone)`, so the date is written in the test.

| Function | Signature |
|---|---|
| `now` | `(c: Clock) -> Instant` |
| `zone` | `(c: Clock) -> Zone` (the zone of the system in the CLI, of the browser in the playground; UTC when it has no IANA name) |

There is no `today()`: it is `clock.now().toDate(zone)` (13.1, rule 7).

**`random`**: the methods of `Random` (decision 0030). In the CLI the numbers come from a
generator in the interpreter (xoshiro256**) seeded by the operating system at the first use; in
the playground it is seeded by the browser; a test chooses the numbers itself with
`test::random(ints, floats)`. The numbers are not fit for passwords or keys.

| Function | Signature |
|---|---|
| `int` | `(r: Random, start: Int, end: Int) -> Int` (from `start` up to but not including `end`, like `list::range`; every number equally likely; fatal error when `end <= start`, 7.3) |
| `float` | `(r: Random) -> Float` (at least `0.0` and less than `1.0`) |

There is no `choice` or `shuffle`: they are a few lines on top of `random.int`.

**`process`**: the methods of `Process` (decision 0030).

| Function | Signature |
|---|---|
| `setExitCode` | `(p: Process, code: Int) -> Unit` (the code the program exits with when it runs to its end, 4.10; the last one set wins; fatal error outside 0 to 255, 7.3) |
| `run` | `(p: Process, command: String, args: List(String)) -> Result(ProcessOutput, String)` |

`process.run` starts `command` with `args`, waits for it to end and returns what it wrote. There
is no shell: the command is looked up on the `PATH`, the arguments reach it exactly as given
(no quoting, globbing, pipes or redirection), and its standard input is empty. `Err` means the
program could not be started (`cannot run gti: No such file or directory (os error 2)`); a
program that ran and failed is an `Ok` with its exit code. In the playground it returns
`Err("cannot run git: the playground cannot run other programs")`; a test builds a `Process`
with `test::process`, which runs nothing and gives what the test wrote.

```
match process.run("git", ["status", "--short"]) {
  Ok(result) -> console.print(result.standardOutput)
  Err(problem) -> console.printError(problem)
}
```

**`processOutput`**: defines `type ProcessOutput { pub ProcessOutput(exitCode: Int,
standardOutput: String, standardError: String) }`, what `process.run` returns. `exitCode` is the
program's exit code, or 128 plus the signal number when a signal stopped it (as shells report
it). Both outputs are text (bytes that are not UTF-8 become U+FFFD). It has no functions.

**`net`**: the methods of `Net` (decision 0031): HTTP requests, one function for every method.

| Function | Signature |
|---|---|
| `send` | `(n: Net, request: HttpRequest) -> Result(HttpResponse, String)` |

`net.send` sends the request and waits for the whole response. Any status, 404 and 500
included, is `Ok(response)`: whether it is a failure is for the program to decide. Redirects are
not followed: a 3xx is a response, with its `location` header. `Err` means no response came, and
its text is `cannot send <METHOD> <url>: <reason>`: the request cannot be sent (below), the host
is not found, the connection is refused or drops, the server's certificate is not valid, there
is no response within 30 seconds (the fixed limit for the whole exchange), or the body is larger
than 10 MB.

- Checked before anything is sent, the same on every host: the URL starts with `http://` or
  `https://` and has a host, and holds only ASCII characters other than spaces and control
  characters (encode the rest as `%XX`); a `Get` or a `Head` has no body; header names are
  letters, digits and ``!#$%&'*+-.^_`|~``, and values have no line break; `Host`,
  `Content-Length`, `Transfer-Encoding` and `Connection` are written by inflexible, not by the
  program.
- Sent: the program's headers in its order, its body as UTF-8, and only what HTTP needs besides
  (`Host`, `Content-Length` for the methods that take a body, and `User-Agent:
  inflexible/<version>` unless the program wrote one). No compression and no cookies.
- Received: header names in lowercase, sorted by name (a header received several times appears
  once per value, in the order received); the body as text (bytes that are not UTF-8 become
  U+FFFD; a `charset` is not read); the body of a `Head` is empty.
- HTTPS certificates are always verified, against the certificates the operating system trusts.
  Proxies come from the environment (`HTTPS_PROXY`, `HTTP_PROXY`, `ALL_PROXY`, `NO_PROXY`).
- In the playground it returns `Err("cannot send GET https://example.com/: the playground
  cannot use the network")`. A test builds a `Net` with `test::net`, which sends nothing and
  gives the response the test wrote for the request it expects; a request it did not expect
  fails the test.

```
let request = httpRequest::HttpRequest(
  method: httpMethod::Post,
  url: "https://api.example.com/notes",
  headers: [entry::Entry(key: "Content-Type", value: "application/json")],
  body: json::serialize(note),
)
match net.send(request) {
  Ok(response) -> console.print("{response.status}: {response.body}")
  Err(problem) -> console.printError(problem)
}
```

**`httpMethod`**: defines `type HttpMethod { pub Get pub Post pub Put pub Patch pub Delete pub
Head }`, the method of an `HttpRequest`; the constructors are `pub`: `httpMethod::Get`. It has
no functions.

**`httpRequest`**: defines `type HttpRequest { pub HttpRequest(method: HttpMethod, url: String,
headers: List(Entry(String, String)), body: String) }`, what `net.send` sends. Every value can
be built (`httpRequest::HttpRequest(...)`); one that cannot be sent is an `Err` of `net.send`.
An empty `body` is no body. It has no functions.

**`httpResponse`**: defines `type HttpResponse { pub HttpResponse(status: Int, headers:
List(Entry(String, String)), body: String) }`, what `net.send` returns when a server answered.
The constructor is `pub`, so a test builds one to check the code that reads it. It has no
functions.

In the playground the console writes to the output panel (stderr lines styled as errors) and has
no input, the clock and zone are the browser's, random numbers are seeded by the browser, there
are no arguments, no environment variables, no other programs and no network (a browser would
only reach the servers that allow it, and would follow redirects itself), and files exist only
in memory for the length of one run. A program that sets an exit code other than 0 ends with
"exited with code N".

**`json`**: defines the type below (decision 0024). Values are built only by this module.

```
type Json {
  Null
  Bool(value: Bool)
  Int(value: Int)
  Float(value: Float)
  String(value: String)
  List(items: List(Json))
  Object(fields: List(Entry(String, Json)))
}
```

| Function | Signature |
|---|---|
| `parse` | `(text: String) -> Result(Json, String)` (RFC 8259; Ints have arbitrary precision; duplicate keys and nesting deeper than 256 are errors) |
| `serialize` | `(value: T) -> String` where `T` is a data type; compact output |
| `decode` | `(j: Json) -> Result(T, String)`, a method: `j.decode()`; `T` is a data type taken from where the result is used, and it is only allowed inside the module of `T` (4.6) |
| `field` | `(j: Json, name: String) -> Result(Json, String)` |
| `at` | `(j: Json, index: Int) -> Result(Json, String)` |
| `toInt` | `(j: Json) -> Result(Int, String)` |
| `toFloat` | `(j: Json) -> Result(Float, String)` (an `Int` is accepted) |
| `toString` | `(j: Json) -> Result(String, String)` |
| `toBool` | `(j: Json) -> Result(Bool, String)` |
| `toList` | `(j: Json) -> Result(List(Json), String)` |

Errors name where they happened: ``expected Int at `server.port`, found String``,
``missing field `port` in `server` ``, ``index 3 is out of range at `tags`: the list has 2
items``.

**`resource`**: defines `type Resource` with the same constructors as `Json`, and the same
`decode`, `field`, `at`, `toInt`, `toFloat`, `toString`, `toBool` and `toList` (with `Resource`
in place of `Json`), plus:

| Function | Signature |
|---|---|
| `load` | `(path: String) -> Resource` |

The argument of `load` must be a string literal: a relative path ending in `.yaml` inside the
`resources/` folder at the project root (no `..`, no `\`, no empty segments). The compiler checks
that the file exists and is valid YAML, and embeds the parsed document in the program, so a
mistake in a resource is a compile error, reported both at the call and inside the YAML file.
`load` is only written as a call with its literal: `["a.yaml"].map(resource::load)` is a compile
error, because the compiler has to read the file where it is named (4.7).

The YAML is a strict subset: block maps and block lists, plain and quoted scalars, `|` and `>`
blocks (with `-` and `+` chomping), comments and one leading `---`. Anchors, aliases, tags, flow
collections (`[a, b]`, `{a: 1}`), several documents, multi-line plain or quoted scalars and
duplicate keys are errors. Scalars: `true`, `false` and `null` are keywords; integers and floats
are read only in the canonical forms of source code (2.5): `10_000`, not `10000` or `1_000`;
`1.5` and `1.0`, not `1.50`; every other scalar is a string, so `no`, `yes`, `0755`, `1e3`, `~`,
`10000` and `1.50` stay text (quote the value or write the canonical form).

**Data types.** `serialize` and `decode` work on data types: `Bool`, `Int`, `Float`, `String`,
`List`, `Option`, `Dict` with `String` keys, `Pair`, `Entry`, `Date`, `Time`, `Instant`, `Zone`
(as text), `Json`, `Resource`, `Order`, `Weekday`, `ProcessOutput`, `HttpMethod`,
`HttpRequest`, `HttpResponse`, `RegexMatch`, and project types made only of data types.
Functions, capabilities (`Console`, `Files`, `Env`, `Clock`, `Random`, `Process`, `Net`), `Set`,
`Duration`, `Regex`, `Unit`, `Result` and type variables are not data. Mapping to
JSON: a record is an object; a sum case without fields is a string (`"Red"`); a case with fields
is an object with a `"type"` key (`{"type": "Circle", "radius": 2.0}`); `None` is `null`; dict
keys are sorted. When decoding, a missing key or `null` gives `None` for an `Option` field, and
unknown keys are ignored.

**`test`** (only inside `tests/`): the assertion, and the functions that make and read fake
capabilities (decision 0032, 12.2).

| Function | Signature |
|---|---|
| `equal` | `(actual: T, expected: T) -> Result(Unit, String)` |
| `console` | `(input: List(String)) -> Console`: `readLine` returns the lines of `input`, then `None` |
| `files` | `(files: List(Entry(String, String))) -> Files`: files with those paths and contents, and no others |
| `env` | `(args: List(String), variables: List(Entry(String, String))) -> Env`: exactly those arguments and variables |
| `clock` | `(now: Instant, zone: Zone) -> Clock`: always says `now` and `zone` |
| `random` | `(ints: List(Int), floats: List(Float)) -> Random`: the numbers to hand out, one per call |
| `process` | `(runs: List(Entry(List(String), Result(ProcessOutput, String)))) -> Process`: the programs it may run and what each gives |
| `net` | `(exchanges: List(Entry(HttpRequest, Result(HttpResponse, String)))) -> Net`: the requests it expects and what each gives |
| `output` | `(console: Console) -> List(String)`: what was passed to `console.print`, one item per call, without the line break |
| `errorOutput` | `(console: Console) -> List(String)`: the same for `console.printError` |
| `exitCode` | `(process: Process) -> Option(Int)`: the last code given to `process.setExitCode`, or `None` |

The builders give a value of the capability's own type, one builder per capability, with no
optional parameters and no function that builds them all. Each call makes a new fake with its
own state; a fake is not data (it cannot be serialized). `output`, `errorOutput` and `exitCode`
only take a fake made by `test::console` and `test::process`.

- **`net`**: each entry is a request the test expects (the key) and what to give back (an
  `Ok(HttpResponse)` or an `Err(String)`). A request matches by being equal to the key: same
  method, URL, headers in the same order, and body; there are no partial matches. The checks
  every host makes before a request leaves (the URL, the body of a `Get`, the header names)
  still run first, with the same messages: a request that fails them is an `Err` for the code
  under test and needs no entry. Each entry answers one request, so a request sent twice needs
  two entries, used in the order listed.
- **`process`**: the key is the command followed by its arguments as one list
  (`["git", "status", "--short"]`), and the value is what `process.run` returns (`Ok` with any
  exit code, or `Err`). Each entry answers one call, in the order listed.
  `process.setExitCode` is recorded, and a code outside 0 to 255 is still a fatal error (7.3).
- **`files`**: paths are opaque text compared exactly, as in the playground's in-memory files.
  `files.write` creates or replaces a file in the fake and a later `files.read` sees it; a path
  that is not in the list and was not written gives the `Err` of a missing file. Two entries
  with the same path are an error of the test.
- **`env`**: a variable that was not configured is `None`; two variables with the same name are
  an error of the test.
- **`console`**: `print` and `printError` are recorded and read with `test::output` and
  `test::errorOutput`; after the last line of input, `readLine` gives `None`.
- **`clock`**: one instant and one zone, returned by every call (there is no clock that moves).
- **`random`**: the integers are given one per `random.int` call and the floats one per
  `random.float` call, each list in the order written; nothing comes from a seed. An integer
  outside the range `random.int` was asked for (`random.int(1, 7)` given `9`) fails the test,
  and so does a float outside `0.0` (included) to `1.0` (not included), when `random.float`
  hands it out: the real `Random` could never return either (`test::random: random.float was
  given 1.0, the 1st float configured, which it could never return (it gives 0.0 up to, but not
  including, 1.0)`).
- A call the test did not configure is a fatal error of the test, and an entry of `net` or
  `process`, or a number of `random`, never used fails a test that returned `Ok` (12.2).

### 13.3 Implementation

Primitives that cannot be written in the language itself (the capabilities, the persistent
vector, internal `String` operations, arbitrary precision `Int`) are native to the interpreter.
The rest of the stdlib is written in inflexible. There is no FFI for programmers: when something
is missing, the answer is a new stdlib module.

