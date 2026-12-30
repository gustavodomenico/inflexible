# 0001. Rust implementation, tree-walking interpreter first, bytecode VM later

- Status: accepted
- Date: 2026-12-30

## Context

Inflexible is a learning project. The implementation language should be good at writing
compilers (sum types, pattern matching, no garbage collector pauses) and able to target
WebAssembly, so the same code can run in the browser playground.

## Decision

- The toolchain is written in Rust (edition 2024, `unsafe` forbidden).
- The first backend is a tree-walking interpreter over a typed AST.
- The architecture is ready for a bytecode VM: backends implement the `Backend` trait in
  `inflexible-eval`, and the typed AST resolves variables to slots.

## Alternatives considered

- **Bytecode VM from the start**: faster programs, but much more work before anything runs.
- **Native compilation** (C, Cranelift, LLVM): postponed; see `ROADMAP.md`.

## Consequences

- Programs run sooner, at the cost of speed until the VM exists.
- The front end (lexer, parser, type checker) is shared by every backend and by the playground.
