# 0034. `decode` is a method of `Json` and `Resource`

- Status: accepted
- Date: 2027-01-01

## Context

Decision 0024 added `json::decode(j)` and `resource::decode(r)`, which read a document into a
value of a data type. Every other function of those modules that takes a document is a method
(`j.field("x")`, `j.toInt()`), but `decode` was written with the module prefix. The stdlib
declarations marked it as an exception, skipped in the test that checks that a function is a
method exactly when its first parameter has the module's own type (decision 0015), with the
comment that it "takes a document but builds a value of the caller's type".

That comment is about the result, not the receiver. The receiver of `decode` is a `Json` or a
`Resource`, so rule 4.3 already makes it a method. The target type `T` comes from the expected
type of the result, and the interpreter gets it from a table the type checker fills for each
call site, keyed by the span of the call. Nothing in that mechanism depends on how the call is
written, so the exception had no technical reason, and it left a function that takes the
module's type first written with the prefix, against rule 4.3 and the row of SPEC 9 that
forbids it.

## Decision

- `decode` is a method: `j.decode()` on a `Json` and `r.decode()` on a `Resource`. The
  declarations in the stdlib of the types crate and of the interpreter mark it as a method, and
  the consistency test has no exception left.
- The result type `T` is chosen as before, from where the result is used (the declared return
  type of the function, an annotation, a `match` on the result), and `decode` is still allowed
  only inside the module that defines the target type (SPEC 4.6). Outside it the error is the
  same, with its message.
- Calling the old form, `json::decode(j)` or `resource::decode(r)`, is the usual error for a
  method called as a function (decision 0015), and its help gives the method form. Naming it as
  a value (`let read = json::decode`) is still an error, because the type it reads comes from
  the call: the help now says to write `document.decode()`.
- The call site that the checker records for the interpreter is the whole method call, so the
  interpreter finds the type of `j.decode()` the same way as before.

## Alternatives considered

- **Keep `json::decode(j)`**: two modules in which a function that takes the module's type
  first is the only one written with the prefix, and one more rule to explain. The cost named
  in `docs/CANDIDATES.md`, that a method form hides the restriction to the target type's module,
  is met by keeping the restriction as an error that names it, in every form.
- **A method of the target type** (`User.decode(j)`): there is no call on a type in the
  language, and the receiver would not be a value.

## Consequences

- One spelling for every function over a document, and the last exception of rule 4.3 in the
  stdlib is gone.
- Programs that decode several types in a row read as chains: `j.field("user")?.decode()`.
- SPEC 4.6, 9 and 13.2, the examples that decode, the tests and the playground's completion
  list use the method form. The syntax tree and token snapshots of four examples change because
  their text does.
- `json::decode` and `resource::decode` stop being valid programs; nothing else changes.
