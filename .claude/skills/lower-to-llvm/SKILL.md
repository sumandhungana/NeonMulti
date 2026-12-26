---
name: lower-to-llvm
description: Generate LLVM IR from NIR while preserving NIR semantics. Use when writing, changing, reviewing or debugging the LLVM backend (neon-codegen-llvm), or when a compiled program behaves differently from what its NIR says.
---

# Lower NIR to LLVM

NIR defines the behavior of every operation. LLVM leaves many of the same cases
undefined, and the optimizer exploits that, so a direct translation can appear
correct until optimizations are enabled.

LLVM changes between releases. Confirm syntax and semantics in the Language
Reference for the version in use.

## Where a direct translation is wrong

| NIR | LLVM problem | Lowering |
|---|---|---|
| `add`, `sub`, `mul` | `nsw`/`nuw` make overflow poison | Emit without either flag |
| `sdiv`, `srem` | Zero divisor and `MIN / -1` are undefined | Trap on zero; for a divisor of -1, produce the negation, or 0 for `srem` |
| `udiv`, `urem` | Zero divisor is undefined | Trap on zero |
| `shl`, `ashr`, `lshr` | An amount of at least the width is poison | Mask the amount with width - 1 |
| `fcmp.ne` | `one` is false for NaN | Use `une`; all others use the ordered form |
| Field and array access | Null access is undefined | Test for null and trap first |
| `array_get`, `array_set` | No bounds check exists | Trap unless index < length, compared unsigned |
| Float arithmetic | Fast-math flags change results | Emit no fast-math flags |

## Structure

- Call `verify_module` first and refuse to continue on errors.
- Block parameters become phis: one per parameter, with one entry per incoming
  edge. A `branch` whose targets are the same block with different arguments
  needs an intermediate block, because a phi cannot tell the two edges apart.
- A lowering that adds blocks, as traps do, changes which LLVM block is the
  predecessor. Phis must name the block that ends in the jump, not the one that
  began the NIR block.
- Emit unreachable NIR blocks correctly or leave them out, with their phi entries.
- `stack_alloc` reserves memory until the function returns. One inside a loop must
  not grow the stack on each iteration, so emit it in the entry block.
- Managed references are `ptr addrspace(1)`, never plain `ptr`, so that stack maps
  can be added without redesigning the backend. `neon_abi::layout` describes objects.
- NIR names may contain any character. Quote or escape symbol names, and never
  depend on debug names being unique.
- Write floating-point constants from their exact bits.
- Take the target triple and data layout as input; do not assume the host is the
  target.

## Tests

- Compare the generated IR for each operation, and run it through LLVM's verifier.
- Execute the edge cases in the table, both unoptimized and at `-O2`.
- Execution tests for macOS ARM64 need that platform. If it is unavailable, report
  that they did not run.
