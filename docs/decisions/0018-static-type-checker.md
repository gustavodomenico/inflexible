# 0018. The static type checker

- Status: accepted; the signature of `main` (`() -> Unit`) was replaced by
  [0027](0027-effects-and-resources.md) (`pub fn main(system: System) -> Unit`) and then by
  [0029](0029-leaner-syntax.md) (`main` takes the capabilities it uses); replaced in part
  by [0028](0028-stdlib-without-imports.md) (stdlib types need no import; constructors in
  patterns are found from the type matched); the "comparable" constraint also refuses
  capabilities: `==` on a capability, or a comparing function instantiated with one, is an
  error (SPEC 3.5)
- Date: 2026-12-30
- Replaces in part: [0015](0015-method-calls.md) (method calls resolved when they run) and
  [0016](0016-resolution-in-the-types-crate.md) (a method call accepted if any module has a
  method of that name)

## Context

The language promises static types (0002), but until now types were only checked when a program
ran: `1 + 2.0`, a wrong argument or a method the receiver does not have were fatal errors marked
`internal`, found only on the path that ran. `inflexible check` and the playground could report
syntax and name errors (0016), not type errors. Error messages are the product: a type error has
to point at the exact expression and say where the expected type came from.

## Decision

- **Pipeline: parse, resolve, type check, IR.** The checker (`inflexible-types`, module
  `typeck`) runs after name resolution and before the IR is handed to a backend. `check`, `run`,
  `test` and the playground's `checkProject` report type errors from the same code; `run` and
  `test` refuse to run a program that has any. Files with syntax errors only report those
  (0013).
- **It works on the syntax tree, not on the IR**, which has spans only where the interpreter
  needs them. Every node of the tree has a span, so every error points at what was written.
- **Names are resolved once.** While building the IR, the resolver records what each name
  means: a local binding (by the span of the name where it is bound), a top-level function, a
  constant, a constructor, a stdlib function or constant. The table is keyed by the **span of
  the identifier**: the tree has no node ids, spans of identifiers never overlap within a file,
  and a span survives cloning or moving the tree, unlike a pointer. The checker reads the table
  instead of keeping its own scopes; a name with no entry already has a resolution error and gets
  the error type.
- **Inference.** Top-level functions and constants have mandatory annotations. A PascalCase name
  in a signature that is not a type is a type variable (SPEC 3.2): it is quantified, instantiated
  with fresh variables at each use and rigid inside the function itself. Inside a function,
  `let`s and lambdas are inferred by unification (Hindley-Milner) **without let-polymorphism**:
  a `let` has one type, so `let id = fn(x) { x }` cannot be used on an `Int` and on a `String`.
  Generic code is written as top-level functions, where the signature says it.
- **Bidirectional where it matters.** A lambda takes its parameter types from the type expected
  where it is written, so `users.map(fn(u) { u.name })` works: the receiver is checked first, so
  `map`'s `T` is known when the lambda is reached. A `match` checks each arm against a known
  expected type (so each wrong arm is reported), or against the first arm. A constructor whose
  expected type is known checks each field against it (`Some(n)` where `Option(String)` is
  expected points at `n`).
- **Deferral.** A field access, method call or `?` on a value whose type is still unknown (a
  lambda stored in a `let` before it is called) waits until the type is known, at the latest
  until the end of the enclosing top-level function; if it is still unknown then, the error is
  "cannot infer the type of `p`", with a help that explains where lambda parameters get their
  types from.
- **Method calls are resolved from the receiver's type** (0015): `Int`, `Float`, `String`,
  `List`, `Dict`, `Set`, `Option`, `Result`, the stdlib types (`Order`, `Entry`, the date types)
  and project types each have their module; `Bool`, `Unit` and functions have no methods. A
  method that is private to another module, or that the receiver's type does not have, is a
  compile error. The interpreter keeps its run-time dispatch, which now always agrees.
- **Stdlib signatures are text in the language's own syntax**, in `inflexible_types::stdlib`:
  a function has `signature: "fn(List(T), fn(T) -> U) -> List(U)"`, a constant its type, and a
  stdlib or prelude type its declaration (`type Entry(K, V) { Entry(key: K, value: V) }`). They
  are parsed once, on first use, by the language's own parser (`parse_type`, `parse_file`); a
  test checks that each signature agrees with the function's arity and method flag and that each
  declaration has the constructors and fields the resolver and the interpreter use. `Int`,
  `Float`, `String`, `List(T)`, `Dict(K, V)` and `Set(T)` are built-in types, available
  everywhere like the prelude.
- **Equality in generic code: an implicit "comparable" constraint**, as Elm's `comparable`.
  Generic code may use `==` and `!=` on a type variable and call functions that compare
  (`list::has`, dictionary keys, set elements, `test::equal`). The checker records which type
  variables each generic function compares, propagates that through the generic functions it
  calls (across modules, to a fixed point), and reports a call that instantiates a compared
  variable with a type holding a function, naming the call: "`search::appears` compares its `T`
  values, but here `T` is `fn(Int) -> Int`". `==` on a function type, or on a type whose values
  hold functions, is an error. The constraint is never written, so signatures stay as they are.
- **Errors without cascades.** An expression with an error has the error type, which unifies
  with anything, so one mistake is reported once; every top-level function is checked, so a file
  reports all its errors.
- **Messages show types as users write them**: `List(Int)`, `fn(Int) -> String`, type
  variables by their written names, `_` for a type not known yet. A mismatch points at the
  expression and adds a secondary label where the expected type came from: the return type, the
  parameter (in the same file), the field declaration, the first arm, the first element.
- **Type-dependent "one way" rules** checked now: `map` (of `list`, `option`, `result`) with a
  function returning `Unit` (use `each`, or `match`); the signatures of conversions (SPEC 3.4,
  including `a::toB` next to `b::fromA`); `main` is `() -> Unit`; a test is
  `() -> Result(Unit, String)`. Unused names, shadowing, forwarding lambdas and formatting stay
  in M6; exhaustiveness is M5c.
- **Rules made precise** while writing the checker (SPEC updated):
  - a type of a module that is not imported is an error ("add `import date`"), not a type
    variable, since a type name means one type in the whole program (0015); a private type of
    another module cannot be named;
  - reading a field needs every constructor of the type to have it: `s.radius` on a `Shape`
    that may be a `Rect` is an error (read it in a `match` arm);
  - a copy with changes (`Ctor(..value, ...)`) needs a type with one constructor: on a sum type
    it would fail at run time when the value is another constructor;
  - a name that starts with `to` or `from` and a capital letter is a conversion, and the rest of
    the name must be a type: `toUpper` is an error, the function is `uppercase`.

## Alternatives considered

- **Checking types on the IR**: the IR has no spans for most nodes and has already lost the
  shape of what was written, so messages would point at the wrong place or nowhere.
- **A typed AST that the IR is lowered from**: the cleanest pipeline, but the resolver would be
  split into a checker and a lowering that repeat the scope rules, which 0016 avoided.
- **Keying the name table by node pointer**: no change to the tree, but it breaks when the tree
  is moved or cloned, and pointers mean nothing in a test.
- **The checker resolving names itself**, with its own scopes: two places that decide what a
  name means, the problem 0016 removed.
- **Let-polymorphism** (generalizing `let`s): more programs type check, but a lambda bound to a
  `let` would have a type with variables the reader never sees; generic code already has a
  place, the annotated top-level function.
- **Rejecting `==` on type variables** (what SPEC 3.5 said before): generic code could not
  search a list or use a dictionary, and would pass an equality function around for every
  lookup. **Declared constraints** (`fn has(xs: List(T: Eq))`): a second kind of type syntax,
  against "one way" and the decision not to have traits.
- **Signatures as Rust values** (a small type DSL in Rust): checked by the compiler, but
  unreadable next to the SPEC tables, and a second syntax for types.
- **Defaulting unknown types** (`Int` for an unknown number): hides mistakes in a language for
  learning; an explicit error is clearer.

## Consequences

- Wrong types, wrong arity, unknown methods and fields, `?` misuse and the rules above are
  compile errors in `check`, `run`, `test` and the playground's live errors.
- The interpreter's type checks stay as a safety net: they are marked `internal`, and the one a
  program can still reach is a non-exhaustive `match`, until M5c.
- Checking the largest example takes about 0.5 ms natively and under 1 ms in the playground's
  WebAssembly build (after the stdlib declarations are parsed once, about 2 ms).
- Adding a stdlib function means writing its signature in `inflexible_types::stdlib`, and marking
  the type variables it compares.
- Exhaustiveness (M5c) can use the types recorded here; the bytecode VM (M7) can use the method
  each call resolves to instead of dispatching at run time.
