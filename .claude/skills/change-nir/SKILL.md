---
name: change-nir
description: Add or change a NIR instruction, terminator, type, constant or module-level construct in neon-nir. Covers every place that must change together (data structures, verifier, printer, parser, tests, docs) and the design questions to settle first.
argument-hint: "[what to add or change]"
---

# Change NIR

## Settle the design first

- **Is it needed?** Prefer combining existing operations, or a runtime call.
- **Is it language-independent?** It must make sense for at least two of the
  planned source languages. Otherwise it belongs in a frontend.
- **What happens for every input?** Overflow, zero, null, NaN, out of range:
  choose a result or a trap. "Undefined" is not an option.
- **Does it touch managed references?** They must stay visible to the garbage
  collector and out of native memory.
- **Can it be reversed later?** If not, or if it contradicts a decision in
  `docs/nir.md`, ask for approval before implementing.

## Change everything together

All paths are in `crates/neon-nir`.

1. `src/instruction.rs` or `src/types.rs`: the definition, with its semantics in
   the documentation.
2. `src/verify.rs`: operand types, result type, and any new `VerifyErrorKind`
   with its message.
3. `src/print.rs`: the text form. Start with a unique mnemonic, put the operands
   in declaration order, and stay on one line.
4. `src/parse.rs`: the reverse, including the `TypeSource` of the result. A
   result type must be known outright or follow from one operand. New operators
   and predicates must be added to the lists there; the compiler does not notice
   if one is missing.
5. `src/lib.rs`: export new public types.
6. `tests/verify.rs`: one accepted use, and each new way to be wrong.
7. `tests/print.rs`: the exact text, which also checks the round trip.
   `tests/parse.rs`: new parse errors, and new operators in the test that covers
   every operator.
8. `docs/nir.md`: only if a rule, a decision or the grammar changed.

If `neon-codegen-llvm` exists, lower the operation there too; see the
`lower-to-llvm` skill. Consider whether `NirVersion::CURRENT` must change.

Finish with the `check-workspace` skill.
