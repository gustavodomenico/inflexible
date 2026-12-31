# 0016. Loading and name resolution live in the types crate

- Status: accepted; replaced in part by [0018](0018-static-type-checker.md) (method calls
  resolved from the receiver's type at compile time)
- Date: 2026-12-30
- Replaces in part: [0014](0014-tree-walking-interpreter-design.md) (where the pipeline lives,
  and how the IR refers to natives)

## Context

Decision 0014 put loading (`loader`) and name resolution (`lower`) inside the interpreter crate:
resolution produced the interpreter's IR directly. So only `run` and `test` reported unknown
names, missing imports or `user::contact(u)` instead of `u.contact()`. `inflexible check` and the
playground's live errors could only show syntax errors, because reaching the resolver meant
going through the interpreter.

The rules have to stay in one place: a second resolver for `check` would sooner or later accept
programs that `run` rejects, or the other way round. The program must still hold no `Rc` (0014),
and the interpreter must not get slower.

## Decision

- **`inflexible-types` owns the front half of the pipeline**: the `SourceProvider`, the loader,
  the resolver and the IR it produces (`ir`). `inflexible-eval` depends on it and keeps only
  what runs: the interpreter, values, the host and the stdlib implementations.
- **One resolver, two entry points.** `load(entry, sources)` loads the entry file and its
  imports and returns the resolved `Program` or the errors of each file. `check(files, sources)`
  loads every given file as a root (and what they import) and returns only the errors. Both run
  the same loader and the same resolver; `check` throws the IR away.
- **The resolver still builds the IR.** Deciding what a name means and giving it a slot or a
  table index is the same walk; splitting it into a checker and a separate lowering would make
  the lowering repeat the scope rules. The resolved IR is also where the type checker and the
  bytecode compiler (M7) can start from, as the crate was planned to do.
- **The stdlib is declared in the types crate** (`inflexible_types::stdlib`): module names,
  functions with their arity and method flag, constants, types and constructors, the prelude
  types. Resolution needs to know what exists, not how it runs. The interpreter's tables list the
  same modules and members in the same order, and a test checks that both declarations match.
- **The IR refers to natives by index** (`NativeId { module, index }`) instead of by
  `&'static NativeFunction`, since the types crate cannot name the interpreter's functions. The
  interpreter turns an index into its function with two array lookups when it evaluates the
  call. Everything else in the IR is unchanged, and so is the run time (measured on a release
  build with a loop of two million iterations that calls stdlib functions, by prefix and as
  methods).
- **Projects.** `inflexible check <folder>` treats the folder as the project root and checks
  every `.ifx` file under it, `tests/` included, whether or not a `main` reaches it.
  `inflexible check <file>` checks the file and its imports, with the file's folder as the root
  (as `run` does), or the folder that contains `tests/` for a test file. The playground checks
  every file of the example together through the WebAssembly `checkProject`.

## Alternatives considered

- **A separate checker that only reports errors**, with `lower` unchanged: two resolvers with
  the same rules, which is what this decision avoids.
- **A resolver that records its decisions in side tables** (by span) for a lowering pass in
  the interpreter: the lowering would still need its own scopes to number slots and captures,
  so the scope rules would exist twice.
- **Resolving into a separate tree and translating it into the interpreter's IR**: no index
  lookups at run time, but two copies of every IR type and a translation pass that has to be
  kept in sync.
- **Making the IR generic over how natives are referenced**: every IR type and the interpreter
  would carry a type parameter, and a translation would still be needed.
- **Leaving the stdlib declarations in the interpreter** and passing them to the resolver: then
  checking a project needs the interpreter crate, and the type checker would have to read its
  signatures from there too.

## Consequences

- `check`, `run`, `test` and the playground report the same resolution errors, with the same
  wording, from the same code. An error that only shows up when running is a fatal runtime
  error (the cases the type checker will take over, 0014).
- `check` of a folder covers every file, so it is stricter than running one entry: a file that
  nothing imports is checked too, and type names must be unique in the whole project (0015). One
  difference goes the other way: a method call is accepted if any module of the project has a
  method of that name, while a run only counts the modules it loads. The type checker will
  resolve method calls from the receiver's type and remove this difference.
- Adding a stdlib function means declaring it in `inflexible_types::stdlib` and implementing it
  in `inflexible-eval`, in the same position; the consistency test fails otherwise.
- `Program` is now a type of `inflexible-types` with public tables, re-exported by
  `inflexible-eval`; it still holds no `Rc`.
