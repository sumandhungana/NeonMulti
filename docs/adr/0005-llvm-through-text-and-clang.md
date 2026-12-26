# 5. Use LLVM through text and clang

Status: Accepted
Date: 2026-12-26

## Context

LLVM can be used as a library, for instance with the `inkwell` crate, or by writing
its textual IR and running a tool.

## Decision

`neon-codegen-llvm` writes LLVM IR as text. `neon-linker` passes it to `clang`, which
optimizes, generates machine code and links.

## Consequences

- No Rust dependency, and no build tied to one version of LLVM.
- `neon emit llvm` shows exactly what LLVM receives.
- Users have to install `clang`.
- Starting `clang` dominates compile time, at about 0.2 seconds for a small program.
- Another backend can be added through the `CodeGenerator` and `Linker` ports.
