# 0015. Method calls for functions that take the module's type first

- Status: accepted; replaced in part by [0018](0018-static-type-checker.md) (method calls
  resolved from the receiver's type at compile time) and [0028](0028-stdlib-without-imports.md)
  (stdlib modules need no import at all)
- Date: 2026-12-30
- Replaces in part: [0007](0007-modules-are-files.md) (the rejection of method syntax, and
  mandatory prefixes for these functions)

## Context

Decision 0007 rejected method syntax: every call outside a module is `module::f(x)`. In
practice, most calls apply an operation to one main value. The stdlib convention (SPEC 13.1)
already puts that value first, so the prefix form reads inside out:

```
io::print(int::toString(list::length(list::filter(xs, isEven))))
```

Data flows from right to left, and the reader has to match parentheses to find out which
function runs first. Gleam, Elixir and F# fix this with a pipe operator. Decision 0010 rejected
the pipe because it gives every call two spellings, `f(x)` and `x |> f`. Method syntax has the
same problem unless one spelling is forbidden.

## Decision

- A function whose **first parameter has the module's own type** is a method: `string::trim`
  (`String`), `list::map` (`List(T)`), `user::contact` (`User`). The first parameter is the
  receiver.
- A method is **only** called as `receiver.name(args)`: `xs.filter(isEven).length()`,
  `"12".toInt()`, `u.contact()`. Writing `module::name(x, ...)`, or `name(x, ...)` inside its
  module, is a compile error whose help gives the method form.
- Functions without a receiver keep the prefix: `user::new`, `list::range`, `dict::fromList`,
  `io::print`.
- A method **passed as a value** keeps the prefix, since there is no receiver to write:
  `xs.map(int::toString)`.
- A method call needs **no `import`**: the receiver's type determines the module.
- The function stored in a field is called the same way: `counter.step(1)`, never
  `(counter.step)(1)`. So a method cannot have the name of a field of its type.
- A type name means one type in the whole program. A project type cannot have the name of a
  prelude or stdlib type, and two project modules cannot declare types with the same name. The
  receiver's type is how a call finds its module.
- `string::join(parts, separator)` becomes `list::join`, a method of `List(String)`:
  `parts.join(", ")`. Its first parameter is a list, not a string.

Until the type checker exists (M5), a method call is resolved when it runs, from the
receiver's value:

| Receiver | Module |
|---|---|
| `Int`, `Float`, `String`, `List`, `Dict`, `Set` | `int`, `float`, `string`, `list`, `dict`, `set` |
| `Option`, `Result`, `Order`, `Entry` | `option`, `result`, `order`, `entry` |
| a project type | its module |
| `Bool`, `Unit`, functions | none: they have no methods |

At compile time, the name of a method call must be the name of a method visible from the
calling module, or of a field. A call that reaches a method the receiver's type does not have,
or a private one, is a fatal error for now. The type checker will turn both into compile
errors.

## Alternatives considered

- **Keep prefixes only (0007)**: one spelling, but nested calls read inside out.
- **Pipe operator** (`xs |> list::filter(isEven)`): rejected again (0010). It is a second
  spelling of every call, and it still needs the module prefix.
- **Allow both `x.f()` and `module::f(x)`**: two ways to write the same call, against the core
  rule of the language.
- **Uniform function call syntax** (any function `f(x, ...)` callable as `x.f(...)`, as in D or
  Nim): every call would have two spellings, and `x.f` would depend on which names are in scope.
- **Methods declared inside types** (`impl`, classes): a second place for functions. Here
  methods are ordinary module functions, recognized by their first parameter.

## Consequences

- Chains read from left to right in the order they run: `text.trim().split(",").map(f)`.
- Code no longer always shows which module a function comes from: `u.contact()` relies on the
  type of `u`. Editors can show it, and the type checker will know it.
- Many `import`s become unnecessary (`string`, `list`, `option`...). They are only needed for
  functions without a receiver, constants and functions passed as values.
- A stdlib function now carries a `method` flag. Resolution enforces the call form, and the
  interpreter dispatches on the receiver's value.
- Adding a function whose first parameter is the module's type changes how it is called: that
  is the rule, not a choice of the author.
