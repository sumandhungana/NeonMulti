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
| `neon-abi` | Native ABI contract, list of runtime functions | none |
| `neon-nir` | NIR data structures, verifier, printer, parser | none |
| `neon-hir` | High-level IR, lowering to NIR | `neon-abi`, `neon-nir` |
| `neon-frontend-java` | Java source to HIR | `neon-abi`, `neon-hir`, `neon-nir` |
| `neon-codegen-llvm` | NIR to LLVM IR text | `neon-abi`, `neon-nir` |
| `neon-linker` | LLVM IR to executable, through `clang` | none |
| `neon-compiler` | The whole pipeline | all compiler crates |
| `neon-cli` | The `neon` executable | `neon-compiler`, `neon-nir` |
| `neon-platform` | Operating system interface | none |
| `neon-runtime` | Runtime library linked into programs | `neon-platform` |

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
10. **The text form is not the versioned serialization format.** It exists for
    reading, tests and hand-written modules.

11. **LLVM is used through text and `clang`.** The backend writes LLVM IR and
    `clang` compiles and links it, so no Rust dependency ties NeonMulti to one
    LLVM version.
12. **Windows x64 is the first platform that runs programs,** because development
    happens there. macOS ARM64 remains the target; it is prepared in
    `neon-linker` but untested.

## Programs

A function `@main() -> i32` is the entry point; its result is the exit code. It
must call the runtime function `@neon_flush` before it returns.
`neon_abi::runtime` lists the runtime functions. `examples/hello.nir` is a
complete program.

Constant data is declared as `data &name = "text"`, or `data &name = hex "00ff"`
if it is not UTF-8, and used through `data_address`.

## Text form

`parse_module` reads what the printer writes. The grammar is line based: each
declaration, block header, instruction and terminator takes one line. `;` starts
a comment, which is not preserved.

- Heap types, functions, blocks and values may be used before the line that
  defines them.
- Names that are not plain identifiers are quoted: `%"3"` is a value named `3`,
  while `%3` is the unnamed value number 3.
- Instructions do not state result types; the parser infers them.
- Unnamed values keep their numbers unless those leave gaps, so parsing and
  reprinting normally reproduces the text.
- The parser reports the first error with its line and column. It checks only
  what it needs to build a module; `verify_module` checks the rest.
