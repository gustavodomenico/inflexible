# 0024. JSON and YAML resources

- Status: accepted; `json::decode(j)` was replaced by the method `j.decode()` (and
  `resource::decode(r)` by `r.decode()`) in [0034](0034-decode-is-a-method.md); YAML numbers are
  read only in the canonical forms of source code: `1.50`, `1_000` and `10000` are strings
  (SPEC 13.2); `resource::load` and `decode` are only written as calls, never passed as values
  (SPEC 4.7)
- Date: 2026-12-31
- Replaces in part: SPEC 13.2 (`resource::text`)

## Context

Programs need to exchange data (JSON, for files and HTTP later) and to ship data with them
(configuration, long texts, fixtures). The language has no reflection, no derive and no FFI;
values of a type are built only inside its module (SPEC 4.6), so the module can validate them.
A conversion `fromX` takes an `X` (SPEC 3.4, checked since 0018). The SPEC planned
`resource::text(path)`, an embedded UTF-8 file, which was never implemented.

## Decision

- **Two source types, one per origin: `Json` and `Resource`.** Each is a parsed document, with
  the same cases:

  ```
  pub type Json {
    Null
    Bool(value: Bool)
    Int(value: Int)
    Float(value: Float)
    String(value: String)
    List(items: List(Json))
    Object(fields: List(Entry(String, Json)))
  }
  ```

  `Resource` has the same cases, holding `Resource` values. `Int` and `Float` are separate, as in
  the language; `Int` keeps arbitrary precision, so large ids survive. An object keeps the order
  of its fields. `Null` exists only as data: the language still has no `null`. Code says where
  data comes from: a `Json` came from `json::parse`, a `Resource` from `resource::load`.

- **A type is read with a conversion from its source**, the one way to read it (3.4):
  `fromJson(j: Json) -> Result(T, String)` and `fromResource(r: Resource) -> Result(T, String)`.
  A module writes the one it needs; a type read from both sources writes both, usually calling
  one private validation function.

- **Automatic decoding inside the conversion.** The compiler knows the shape of every type, so
  nobody writes field-by-field code: `j.decode()` with `j: Json` gives `Result(T, String)` and
  `r.decode()` with `r: Resource` does the same, with `T` from the context (written
  `json::decode(j)` and `resource::decode(r)` when this decision was made; decision 0034 made
  them methods).
  - Decoding builds a value, so it follows 4.6: it is allowed only where a `T` may be built,
    inside `T`'s module.
  - A nested value of a project type from another module is read by that module's conversion
    for the same source (`address::fromJson` while decoding a `Json`, `address::fromResource`
    while decoding a `Resource`), so every module validates its own part. A missing conversion
    is a compile error that names it.
  - Fields are matched by name (camelCase keys); `Option` is `null` or absent, or the value; a
    `Dict` with `String` keys is an object; date types are read with their `fromString`; a sum
    type is read from its case: `{"type": "Circle", "radius": 2.0}`, or `"Monday"` for a case
    without fields.
  - Errors name the path: "missing field `name`", "expected Int at `server.port`, found
    String".
  - *Data types* are those decoding and encoding accept: Bool, Int, Float, String, List,
    Option, Dict with String keys, Pair, Entry, the date types, `Json`/`Resource` themselves,
    and project types made of those. A type that holds a function is not a data type; this is an
    implicit constraint checked like the comparable constraint of 0018.

- **Reading by hand**, for documents without a fixed shape: methods on `Json` and on `Resource`
  that return a `Result` whose error names the path: `field(d, name)`, `at(d, index)`, and the
  conversions `toInt`, `toFloat`, `toString`, `toBool`, `toList` ("expected Int at
  `server.port`, found String"). `j.toString()` is the string inside a `String` case, not a
  serialization.

- **JSON**: `json::parse(text: String) -> Result(Json, String)`, and
  `json::serialize(value: T) -> String` for any data type: fields become keys, with the
  encoding described above. The output is compact, one way; there is no pretty printer.
  (`toString` is taken by the method above, so writing JSON text has its own name.)

- **Resources are YAML, and only YAML.** `resource::text` is replaced by
  `resource::load(path: String) -> Resource`. The path is a string literal of a `.yaml` file
  inside `resources/` at the project root. The compiler reads the file, parses it, reports a
  missing file or invalid YAML as a compile error pointing into the YAML, and embeds the value,
  so loading cannot fail at run time. A long text is a YAML block (`|`). Configuration, texts
  and fixtures are all the same mechanism. YAML is read only at compile time: the module is
  named after what it does (an embedded resource), not after the format, since there is no
  `yaml::parse` at run time.

- **A strict YAML subset**: block mappings and sequences, plain and quoted scalars, block
  literals (`|`, `>`), comments. No anchors, aliases, tags, flow collections or multiple
  documents. Scalars have no implicit types beyond the unambiguous ones: `true`/`false`,
  integers and floats in the language's own canonical forms, `null`; anything else is a
  string, so `no` and `0755` stay strings, and so do `10000`, `1_000` and `1.50`, which are not
  canonical (`10_000`, `1.5`). Keys are strings and unique.

Usage:

```
// user.ifx
pub fn fromJson(j: Json) -> Result(User, String) {
  let user = j.decode()?
  match user.age < 0 {
    True -> Err("age cannot be negative")
    False -> Ok(user)
  }
}

// config.ifx
pub fn fromResource(r: Resource) -> Result(Config, String) {
  r.decode()
}

// main.ifx
let user = user::fromJson(json::parse(body)?)?
let text = json::serialize(user)
let config = config::fromResource(resource::load("config.yaml"))?
```

- **Examples in the playground**: a category with JSON to and from a type (validation and a
  nested type from another module included), reading a document by hand, and configuration and
  a long text from a YAML resource.

## Alternatives considered

- **One shared type for both sources** (`Data`, or calling it `Json` for YAML too): one
  conversion per type and one set of methods, but the name is either generic or wrong for YAML,
  and code no longer says where data came from. In practice a type comes from one source
  (configuration from a resource, a payload from JSON), so two conversions are rarely both
  written; the duplication stays in the standard library.
- **Hand-written decoders for every type** (Elm's decoders): explicit, but dozens of
  repetitive lines per type, and the shape is already known to the compiler.
- **`json::parse` returning any `T` directly, with an implicit `validate` hook**: shorter, but a
  function called by name rather than by code, and a type without the hook could be built from
  outside its module, against 4.6.
- **`fromJson(text: String)`**: breaks the conversion rule (3.4); the text is first parsed into
  a `Json`.
- **`fromResource()` without an argument, loading a fixed file**: not a conversion, and the
  path must be a literal at the `resource::load` call.
- **Full YAML 1.2**: anchors, tags and implicit typing (`no` becoming `false`) are traps; a
  strict subset reads the same way everywhere.
- **Resources as plain text** (`resource::text`): a second format next to YAML, with no
  structure; a YAML block covers long texts.
- **A module named `yaml`**: next to `json` it would promise `parse` and `serialize` at run
  time, which YAML does not have.
- **Pretty-printed JSON**: a second output format; add it only if it is missed.
- **Translations** (one YAML per language with the same keys, checked by the compiler):
  planned for later (ROADMAP).

## Consequences

- New modules `json` and `resource` (rewritten); SPEC 13.2 and 4.6 updated (decoding as a way
  to build a value); a YAML parser in the compiler (front end, also in the playground's
  WebAssembly build) and a JSON parser and printer in the interpreter.
- Two document types with the same cases and the same reading methods, implemented once
  internally.
- The type checker gains the "data type" constraint and the target type of each `decode`; the
  interpreter needs that type at the call site, recorded by the checker.
- The playground needs resources: an example's `resources/` folder is loaded with its files.
