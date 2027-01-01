# 0037. Helper functions are allowed in the standard library

- Status: accepted
- Date: 2027-01-01
- Amends: SPEC 13.1, rule 7, which decisions 0017, 0023, 0029, 0031 and 0036 cited as the reason
  a function was left out

## Context

Rule 7 of SPEC 13.1 said there is no function that is merely a simple combination of others
(`list::first`, `list::sum`, `list::any`, `option::isSome`). It was written to keep "one way to
do each thing", but it applied that rule to the wrong things. What the language refuses twice is
its structure: `for` and `while` next to recursion, `Int16` and `Int32` and `BigDecimal` next to
`Int`, `List` and `Array` and `LinkedList` next to each other. Those give a reader two models to
learn. A helper function does not: `xs.first()` is understood at once, and `xs.at(0)` stays the
general way to read an index. Without helpers in the stdlib, every team writes its own, and a
project ends up with three spellings of `first`, which is the opposite of the goal.

## Decision

1. **A function that is a simple combination of others may be in the standard library.** Each one
   is added by a decision of its own, not by default, so the library does not grow without
   review.
2. **One name per concept stays (rule 4).** A helper has one name in every module, with no
   synonyms (`first` and not also `head`), and one meaning for that name everywhere.
3. **"One way" is about constructs and types.** No loops, no second integer type, no second
   list type, and the rest of the tables of SPEC sections 9 and 13.
4. **A module has the functions of its own type.** An abstraction such as a `Queue` or a `Stack`
   may be a type of its own built on a `List`, with its functions (`enqueue`, `dequeue`) in its
   own module. The functions of a queue are never added to `List`.
5. **Nothing is added by this decision.** `list::first`, `list::sum`, `list::any`,
   `option::isSome` and the others stay out until a decision adds them. The translation table of
   section 9 keeps sending `first` and `sum` to `list::slice` and `list::fold` for now.

## Alternatives considered

- **Keep rule 7.** A library of the few primitives. Rejected: it makes a common case a step
  longer in every program (`xs.at(0).withDefault(x)`), and leaves each team to write its own
  helpers.
- **Allow them all at once.** Rejected: without a decision per function, synonyms and
  near-duplicates (`head`, `first`, `getFirst`) arrive by habit. Each helper is reviewed for its
  name and its meaning.
- **Make the hand-written form a compile error whenever a helper exists** (`at(0)` becomes
  "use `first`"). Not chosen here: `at(0)` is a general index read, not a second way to write
  `first`, and the rule of one way applies to constructs. A later decision can still reject a
  specific form when it finds a real source of mistakes.

## Consequences

- The stdlib can grow by small functions, one decision at a time, with the name and the
  meaning fixed.
- Earlier decisions that left a function out because of rule 7 are still right about what
  exists today, and can be revised one by one.
- An abstraction over a collection is a module of its own, which keeps `List` small.

## What changes

- **SPEC 13.1**: rule 7 is rewritten as above.
- **Decision 0035**: two passages that cited rule 7 are reworded (section 4, section 7).
