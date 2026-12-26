---
paths:
  - "crates/neon-{compiler,hir,nir,optimizer,codegen-llvm,linker,cli}/**"
  - "crates/neon-frontend-*/**"
---

# Compiler rules

Every compilation stage must have a clear input and output.

Java source -> AST -> HIR -> NIR -> Optimized NIR -> LLVM IR -> Native Executable.

- Do not skip compiler stages or directly generate machine code from Java parsing logic.
- Preserve source locations for diagnostics.
- Verify NIR after each pass that changes it, at least in tests.
