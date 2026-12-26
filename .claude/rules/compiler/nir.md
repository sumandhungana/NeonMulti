---
paths:
  - "crates/core/neon-nir/**"
  - "docs/nir.md"
---

# NIR rules

- NIR must not contain language-specific syntax.
- `neon-nir` depends on no other crate in the workspace, and never on LLVM.
- Keep instructions and terminators separate.
- Identifiers are typed indices, never strings. Names are debug information only.
- Every operation has defined behavior for all inputs; say what it is in the
  documentation of the operation.
- Building IR may produce invalid modules. Rejecting them is the verifier's job.
- The printer never fails, and the parser reads back whatever it prints for a
  valid module.
- `docs/nir.md` records approved decisions. Do not contradict one without asking.

Use the `change-nir` skill to add or change an operation, type or terminator.
