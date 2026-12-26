# 3. NIR is typed SSA with block parameters

Status: Accepted
Date: 2026-12-26

## Context

NIR is the contract between all languages and all backends. LLVM IR itself uses SSA
form, in which each value is defined once. Where control flow meets, either phi
instructions or block parameters select a value.

## Decision

NIR is typed SSA. Blocks have parameters, and jumps pass arguments. Identifiers are
typed indices, and names exist only for reading.

## Consequences

- Merging is part of the jump, so there are no special instructions that must come
  first in a block.
- The LLVM backend converts parameters to phis, adding a block if a branch has two
  edges to the same target.
- Frontends do not deal with SSA; `neon_hir::lower` produces it.
