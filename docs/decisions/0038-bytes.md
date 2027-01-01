# 0038. The `Bytes` type and module

- Status: proposed
- Date: 2027-01-01
- Extends: [0037](0037-helper-functions-in-the-stdlib.md) (the rule for helper functions)

## Context

A `String` is valid UTF-8 text. Everything the language reads from the outside is a `String`, and
bytes that are not UTF-8 become U+FFFD. So an image, a zip or a file that is not text cannot be
read, kept or written intact. The candidate "Binary data" named the need and waited for the first
program that needs it. This decision defines the type and its module only, and is complete
without anything that reads or writes the outside: no existing function changes, and the
functions that would produce or consume a `Bytes` are another decision.

## Decision

### 1. A type of its own, not a `List`

`Bytes` is a data type of the prelude, in the stdlib module `bytes` (no import, 0028): an
immutable sequence of values from 0 to 255.

- **It is not a `List(Int)`.** A list keeps each element as a value of the interpreter, many
  times the size of a byte, so a 1 MB file would take tens of megabytes, and nothing would say
  that a value is between 0 and 255. `Bytes` is stored compactly, and a value outside the range
  cannot be in it.
- **It is not a `List(Byte)`.** That needs a `Byte` type, which is a second integer type, and
  the language has one (`Int`).
- **`String` is the precedent.** A `String` is a sequence of graphemes and is not a
  `List(String)`: the invariant and the operations are its own. `Bytes` is the same kind of
  type, and a `Bytes` and a `List(Int)` are different concepts (binary data, a collection of
  numbers), so this is not a second way to write the same thing.
- **The element is an `Int`.** `b.at(0)` gives an `Int` from 0 to 255.

### 2. The module

Every function of the module is a method when its first parameter is a `Bytes` (SPEC 13.1).

| Function | Signature | Meaning |
|---|---|---|
| `empty` | `Bytes` | the value with no bytes |
| `length` | `(b: Bytes) -> Int` | the number of bytes |
| `isEmpty` | `(b: Bytes) -> Bool` | whether there are none |
| `at` | `(b: Bytes, index: Int) -> Option(Int)` | the byte at an index, `None` out of range |
| `slice` | `(b: Bytes, start: Int, end: Int) -> Bytes` | the bytes from `start` up to `end`, with the rules of `list::slice` |
| `append` | `(b: Bytes, other: Bytes) -> Bytes` | the two one after the other |
| `toString` | `(b: Bytes) -> Result(String, String)` | the text, when the bytes are valid UTF-8 |
| `toList` | `(b: Bytes) -> List(Int)` | one `Int` per byte |
| `fromList` | `(values: List(Int)) -> Result(Bytes, String)` | `Err` when a value is not from 0 to 255 |

and in the `string` module, the other half of the conversion (SPEC 3.4: a conversion exists once,
in the module of its source):

| Function | Signature | Meaning |
|---|---|---|
| `toBytes` | `(s: String) -> Bytes` | the UTF-8 of the text |

- **The two directions differ on purpose.** Text to bytes cannot fail, so `toBytes` returns a
  `Bytes`. Bytes to text can, so `toString` returns a `Result`, and the `Err` says where the first
  invalid byte is (`the bytes are not UTF-8: invalid byte at index 3`). Nothing is replaced
  silently: a `Bytes` never becomes a `String` with U+FFFD in it. `toString` returns a `Result`,
  so a `Bytes` is not interpolated (`"{b}"` is an error, SPEC 3.4), which is right: there is no
  text for it.
- **There is no literal.** A `Bytes` comes from `"text".toBytes()`, from `bytes::fromList`, or
  from the world once the next decision lets it. `bytes::empty` exists because `fromList([])`
  would make the caller handle a `Result` that cannot be `Err`.
- **Equality and order.** `==` and `!=` compare the bytes, and `compare` orders them
  lexicographically by byte value, so a `Bytes` can be a `Dict` key and a `Set` element.
- **`slice` and `append` are values.** Nothing is changed in place (0002); an implementation may
  share memory for a slice.
- **Size.** A `Bytes` is at most 268,435,456 bytes (256 MiB), the limit padding already has;
  an `append` that would pass it is a fatal out of memory error with a message that names the
  limit, and `fromList` and `toBytes` check it before building anything.
- **No more than this.** No `indexOf`, `startsWith`, `concat`, `map` or `filter`: those are
  helpers, each with a decision of its own (0037), and a program that needs a per-byte
  operation goes through `toList()`.

### 3. What it is not, yet

- **It is not serialized.** `json::serialize` and the YAML writer do not accept a record with a
  `Bytes` field, a compile error whose help says that JSON has no bytes and that the encoding
  (base64 is the usual) is a decision that is not taken. Choosing one silently would be a hidden
  convention.
- **There are no text encodings** (hex, base64). The name `toBase64` is a conversion to a type
  called `Base64` for the compiler (SPEC 3.4), so these functions need another name and a
  decision of their own.
- **No function that reads or writes the outside changes here.** Every function that reads or
  writes the outside keeps the types it has. Which of them give or take a `Bytes` is another
  decision.
- **No stream.** A value that is read a piece at a time has a position and a closed state, which
  the language's values do not have (0027 left "resource" for later). Data that does not fit in
  memory is a separate candidate, "Streaming", with two shapes that need no such value: a read at
  an offset (`files.readBytes(path, offset, length)`, the program recursing with the next offset)
  and a fold over chunks (`serve`'s shape). `Bytes` is the chunk either would use.

## Alternatives considered

- **`List(Int)` for binary data.** No new type. Rejected: the memory and the time per byte, and
  no invariant (section 1).
- **`List(Byte)` with a `Byte` type.** Rejected: a second integer type.
- **A mutable buffer** (`Buffer`, a byte array that grows). Rejected: the language has no
  mutation, and `append` of immutable values is the same operation with a value.
- **Text with escapes for the bytes that are not text** (a `String` that may hold any byte).
  Rejected: a `String` is always UTF-8, and a type that sometimes is not breaks every function
  of the module (`length`, `uppercase`, `compare`).
- **A `Bytes` literal** (`b"..."`). A second syntax for what `"...".toBytes()` says, and it would
  need its own escape rules.
- **`toString` that replaces what is not UTF-8** (U+FFFD). Rejected: that is the loss this
  decision exists to end.

## Consequences

- A program can hold binary data, compare it, cut it and turn it into text or a list, but it
  cannot yet receive it from the outside: alone, the type serves tests and programs that build it
  from text. Its value arrives with the decision on what gives and takes a `Bytes`.
- That decision has a first question that comes from here: whether a function that today gives a
  `String` and could give binary data changes its type to `Bytes` (one way, and text is one
  `toString` away), or keeps a text function next to a binary one.

## What changes

- **SPEC**: 3.1 (the type `Bytes`), 3.4 (the conversion `toBytes` in `string`), 3.5 (equality and
  order), the list of data types in 13.2 and the note that a record with a `Bytes` cannot be
  serialized, 13.2 (the module `bytes`, and `toBytes` in `string`), and the note in CANDIDATES
  ("Binary data": the type decided, the reading and writing still open).
- **Stdlib and type checker**: the type and the module declarations, the conversion rules
  (`toBytes` and `toString` returning a `Result`), the compile error for serializing it.
- **Interpreter**: a value of the kind that keeps the bytes compactly (shared, with a range for
  `slice`), the natives of the table, the size limit, the failure report of `test::equal` showing
  a `Bytes` as hexadecimal, truncated.
- **Playground**: the completions and the cheat sheet.
- **Tests and an example**: unit tests of each function and of the limits, type fixtures
  (interpolation, serialization, the conversion rules), and one example of text to bytes and
  back, with the `Err` of invalid UTF-8.

## Open questions

- **Text encodings** of bytes (hex, base64, base64url): the names, and whether they are one
  function with a choice or one each (0037 lets them be helpers).
- **Which functions give and take `Bytes`**: another decision.
- **Whether `json::parse` and the other parsers accept a `Bytes`** as well as a `String`.
- **Streaming**: the candidate above.
