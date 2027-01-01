# 0021. The "one way" semantic rules

- Status: accepted; replaced in part by [0028](0028-stdlib-without-imports.md) (stdlib modules
  are never imported, and a constructor in a pattern uses no import); [0029](0029-leaner-syntax.md)
  adds two rules: `toString()` as the last step of an interpolation, and a function that only
  forwards its parameters to a constructor
- Date: 2026-12-31

## Context

The SPEC states several "one way" rules that nothing checked until now: nothing may be left over
(SPEC 1, decision 0008), a lambda names an unused parameter `_` (4.8), no shadowing (5.2), a
lambda that only forwards its arguments is the function itself (4.8), a `match` arm that only
propagates a failure is `?` (5.6), a `match` whose arms all match the same expression again is
one `match` with several subjects (5.3), a constant is made of literals, constructors and
operators over other constants (4.9), and a module's type has the module's name (4.1). Programs
that broke them compiled. Decision 0018 left them for M6. Formatting (SPEC 8) and `inflexible
fmt` are a separate part of M6.

Some rules need the scopes, which only the resolver has (decision 0016); others need the method
each call resolves to, which only the type checker knows (decision 0018). The playground checks
on every keystroke, and an example takes well under a millisecond to check in WebAssembly, so
the rules must cost no more than a walk of the tree.

## Decision

- **Where each rule lives.**
  - The resolver (`resolve.rs`), which owns the scopes: shadowing, unused parameters, `let`s,
    lambda parameters and pattern bindings, constant values, and the name of the module's type.
  - A new pass, `oneway.rs`, after the type checker, on the syntax tree, with the names the
    resolver recorded and the method each call resolved to (the checker now returns them,
    keyed by the span of the method's name): unused private functions and constants, unused
    imports, forwarding lambdas, propagating arms and redundant nesting. It is one walk of each
    module.
- **How use is tracked.**
  - Locals: the resolver already records, for each name it resolves, the binding it refers to.
    It also keeps the bindings of the top-level declaration being lowered, with what introduced
    each one, and at its end reports those no name refers to. A use inside a lambda counts: the
    capture records the original binding.
  - Top-level declarations: the walk records which declarations of the module each one uses,
    by name (`helper(x)`, `limit`) or by a method call that resolved to it (`c.advance()`). A
    private declaration is used when a public declaration of its module reaches it, directly or
    through other declarations. So a function that only calls itself, or two private functions
    that only call each other, are unused. One that is only used by an unused one gets "is only
    used by `a`, which is never used".
  - Imports: an import is used when its module is written as a prefix (`list::range`,
    `shape::Circle(...)` in an expression or a pattern) or when its type is named in a type
    position (a signature, a field, a constant). Method calls need no import (decision 0015), so
    they do not use one.
- **The rules, as decided** (SPEC updated):
  - **Nothing left over** covers `let`s, parameters of top-level functions (they have no `_`,
    decision 0011: "remove it, or use it"), lambda parameters ("rename it to `_`"), pattern
    bindings ("write `_`", or `.._` for a rest), imports, and private top-level functions and
    constants. The SPEC says "nothing may be left over" without listing functions; a private
    function nothing reaches is dead code, as much as an unused `let`, so it is included. Public
    declarations are the module's interface and are never reported. Unused constructors of a
    type are not checked.
  - **No shadowing**: a name cannot be bound while the same name is in scope: a parameter,
    `let`, lambda parameter or pattern binding of the enclosing function and lambdas, or a
    function or constant of the module (a local with that name would hide it). Names in sibling
    scopes (two lambdas, two arms of a `match`) do not clash, since neither is visible in the
    other.
  - **Forwarding lambdas**: the body is only a call (no `let`), and the call receives the
    lambda's parameters, all of them, unchanged and in order. The callee can be a function by
    name (`fn(x) { double(x) }` is `double`), by prefix (`list::range`), a local function value,
    a method called on the first parameter (`fn(n) { n.toString() }` is `int::toString`,
    `fn(a, b) { a.compare(b) }` is `int::compare`, a project method is `user::contact`, or
    `contact` inside its module), or a function stored in a field (`fn(x) { counter.step(x) }`
    is `counter.step`, when the receiver is a name or field reads that do not use the
    parameters). The help names the function as it would be written, and the import it needs
    when the module is not imported. Not forwarding: arguments in another order, extra
    arguments, a parameter named `_`, a callee that is a parameter, `?` or a call on the result.
  - **Propagating arms**: an arm whose body is `Err(e)` while one of its patterns, for any
    subject, is `Err(e)` with the same binding, or whose body is `None` while one of its
    patterns is `None`. The help suggests `?`.
  - **Redundant nesting**: every arm's body is a `match` (not a block), their subjects are
    written the same (spaces, line breaks and parentheses aside), and they use nothing the arm's
    patterns bind. The help shows the single `match` with both lists of subjects.
  - **Constants**: literals (with interpolation of constant values), lists, constructors,
    operators and constants (of the module, of other modules, of the stdlib). A call (method
    calls included), a lambda, a `match`, a field read or a function used as a value is an
    error at that part of the value.
  - **The module's type** has the module's name in PascalCase in every file, `main.ifx` and test
    files included. The help suggests the rename and the file the type would otherwise live in.
- **No cascades.** A binding that is part of another error (a parameter declared twice, a name
  bound twice in an arm, a name bound again) is not also reported as unused. When a top-level
  declaration has an unknown name, which may be a misspelled local, its unused bindings are not
  reported. When a module has an unknown name, an unknown prefix or a method call that did not
  resolve, its unused imports and declarations are not reported. A private function or
  constant named from another module (already an error there) is not reported as unused.
- **Messages** follow the existing style: the primary label says what is wrong ("never used",
  "bound again", "the same as `int::toString`"), a secondary label points at the earlier
  binding or the outer `match`, and the help says how to fix it.

## Alternatives considered

- **One "one way" pass after the type checker for everything**, with its own scopes: the scope
  rules would exist twice, which decision 0016 avoids. Keeping shadowing and unused locals in
  the resolver uses the scopes that already exist.
- **Counting a private function as used when anything refers to it**, even itself: simpler,
  but a function that only calls itself, or a pair that only call each other, would never be
  reported, and they are the most common dead code in recursive programs.
- **Exempting top-level names from shadowing**: `let total = ...` next to a function `total`
  would compile, and inside that scope `total` would mean the local. One name, one meaning.
- **Exempting `main.ifx` from the type name rule**: test programs often put a type in the entry
  file, but the SPEC has no exception, and "one way" means the type lives in its own module.
- **Making `?` the only answer for propagating arms when the enclosing function can return the
  failure**: the SPEC says the arm is an error wherever it is; when `?` does not fit, `map` or
  `mapError` does, and the help says to use `?`.
- **Comparing the subjects of a redundant nesting by source text**: line breaks and parentheses
  would make the same expression look different. A structural comparison of the tree is short.

## Consequences

- `check`, `run`, `test` and the playground's live errors report these rules, from the same
  code. The 34 examples already followed them, so none changed.
- Interpreter, type checker, CLI and WebAssembly tests whose programs broke a rule were fixed
  without changing what they test. One-file test programs that declare a type are now checked
  as the module of that type (`type Shape` as `shape.ifx`) instead of `main.ifx`.
- Checking every example in the playground's WebAssembly build takes the same time as before
  (a mean of about 0.3 ms per example, 0.7 ms for the slowest, measured with `checkProject`).
- Formatting (SPEC 8) and `inflexible fmt` remain for the second part of M6.
