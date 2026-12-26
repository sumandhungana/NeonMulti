# 8. One HIR for all frontends

Status: Proposed
Date: 2026-12-26

## Context

The project's plan mentions a "Java HIR". Most work between a checked syntax tree and
NIR, however, is the same for all languages: turning variables into SSA values, and
loops into blocks.

## Decision

There is a single HIR in `neon-hir`, and a single lowering to NIR. HIR is a tree with
resolved names, explicit types and conversions, structured control flow and
assignable variables. Its scalar operations are those of NIR.

## Consequences

- Frontends do not have to construct SSA form, the most error-prone part.
- HIR must stay independent of languages. Where they differ, frontends spell out the
  difference.
- A frontend can still produce NIR directly, as the one for NIR text does.
