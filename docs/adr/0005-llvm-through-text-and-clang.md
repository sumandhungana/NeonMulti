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
- For large programs, optimizing in LLVM dominates. From 1 MB of LLVM IR on, `clang` therefore
  leaves the work to `lld`, which optimizes the whole program and then generates machine code
  for up to 8 parts of it at the same time. That saves about 30 percent. In a small benchmark,
  programs compiled that way were about as fast, between 18 percent faster and 10 percent
  slower. It is only used with llvm-mingw on Windows, where it was tested, and if it fails,
  `clang` does everything as before.
- Another backend can be added through the `CodeGenerator` and `Linker` ports.
