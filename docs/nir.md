# NIR design

NIR is the typed SSA contract between language frontends and native code
generation. The API documentation of `neon-nir` is the reference for individual
types and operations; this page records the rules and the reasons behind them.

## Example

```text
module loops

function @sum(%n: i32) -> i32 {
entry:
    %3 = const.i32 0
    %4 = const.i32 1
    jump header(%n, %3)
header(%i: i32, %total: i32):
    %5 = icmp.sgt %i, %3
    branch %5, body, exit
body:
    %6 = add %total, %i
    %7 = sub %i, %4
    safepoint
    jump header(%7, %6)
exit:
    return %total
}
```

`cargo run -p neon-nir --example hello` builds, verifies and prints a minimal module.

## Crates

| Crate | Purpose | Workspace dependencies |
|---|---|---|
| `neon-abi` | Native ABI contract (version only so far) | none |
| `neon-hir` | High-level IR (placeholder) | none |
| `neon-nir` | NIR data structures, verifier, printer | none |
| `neon-cli` | The `neon` executable | `neon-nir` |

## Decisions (approved 2026-12-26)

1. **Identifiers are typed indices.** `ValueId`, `BlockId` and the rest are
   distinct types over `u32`. Names are optional debug information; the printer
   makes them unique.
2. **Block parameters replace phi instructions.** Each jump supplies arguments
   for its target's parameters. This keeps merges out of the instruction list
   and maps directly onto LLVM phis.
3. **Function parameters are function-level values.** The entry block, always
   the first, has no parameters and cannot be jumped to.
4. **Integers have no signedness.** Operations do, as in `sdiv` and `udiv`.
5. **No operation has undefined results.** Integer overflow wraps, `MIN / -1`
   wraps, and shift amounts are taken modulo the bit width. Division by zero,
   null dereference and out-of-bounds access trap. Frontends that need catchable
   errors emit explicit checks. Code generation must uphold this where the
   backend's native instructions differ.
6. **Managed references are not pointers.** `ref $T` and `ptr` never mix, and
   the verifier rejects placing a reference in native memory, where a collector
   could not find it.
7. **Reference types are exact.** There is no subtyping or cast yet.
8. **Runtime calls are distinct from ordinary calls**, both in the declaration
   and at the call site.
9. **Construction is permissive, verification is strict.** Builders do not
   reject invalid IR; `verify_module` reports all violations at once.
10. **The text form is for reading.** It has no parser yet and is not the
    versioned serialization format.
