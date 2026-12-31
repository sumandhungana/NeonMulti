---
paths:
  - "crates/adapters/languages/**"
  - "crates/core/neon-hir/**"
---

# Frontend rules

- A frontend is the only place that knows its source language. Its semantics
  reach NIR as explicit operations and runtime calls, not as new NIR concepts.
- Where NIR traps but the language raises a catchable error, such as null access,
  bounds and division by zero in Java, emit an explicit check.
- Attach source locations to every instruction that can fail.
- A frontend produces HIR. `neon_hir::lower` builds SSA form; do not do so in a
  frontend.
- Take the expected output of test programs from the language's own
  implementation, never from NeonMulti.
- The Java frontend targets a subset of Java 21. Report unsupported features as
  errors; never compile them to something approximate.
