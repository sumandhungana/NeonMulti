---
paths:
  - "crates/{core,application,adapters}/**"
---

# Compiler rules

Every compilation stage must have a clear input and output.

Java source -> AST -> HIR -> NIR -> Optimized NIR -> LLVM IR -> Native Executable.

- Do not skip compiler stages or directly generate machine code from Java parsing logic.
- Run each stage through the `Tracer`, so that `--trace` shows it.
- Preserve source locations for diagnostics.
- Verify NIR after each pass that changes it, at least in tests.
