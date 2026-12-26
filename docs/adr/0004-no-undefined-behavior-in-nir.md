# 4. NIR has no undefined behavior

Status: Accepted
Date: 2026-12-26

## Context

LLVM leaves cases such as signed overflow, `MIN / -1` or shifting too far undefined,
and optimizes on that assumption. Java and Go define them. Different backends and
optimization levels must not change what a program does.

## Decision

Every NIR operation defines its result for every input. Integers wrap, shift amounts
are taken modulo the width, and float-to-integer conversions saturate. Division by
zero, null access and access out of bounds trap.

## Consequences

- The LLVM backend adds checks around some instructions. LLVM removes those it can
  prove unnecessary.
- A language that raises an error where NIR traps needs its own check. HIR has
  `CheckedDivide` for this.
- Optimizations that rely on undefined behavior, as in C compilers, are not available.
