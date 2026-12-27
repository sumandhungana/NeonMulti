# 11. Allocate managed memory without freeing it, for now

Status: Replaced by ADR 17
Date: 2026-12-27

## Context

Java strings and arrays need a managed heap. A precise garbage collector needs maps of
the references on the stack, which LLVM can provide but which take considerable work
in the backend and the runtime. Without strings and arrays, however, hardly any
everyday program can be compiled.

## Decision

`neon-memory` hands out memory and never frees it. The rest is built so that a
collector can be added later:

- References have their own type in NIR, and their own address space in LLVM IR. They
  are never stored in native memory.
- Objects start with a header of 8 bytes that is reserved for the collector.
- All managed memory comes from a single function of the runtime.
- Loops contain safepoints in NIR, which generate no code yet.

The compiler avoids creating temporary strings where it can. Printing joined text, for
example, prints the parts.

## Consequences

- Programs that run briefly are fast: an allocation is an addition.
- Programs that keep allocating run out of memory. Building a long string with `+=` in
  a loop is the most likely case, since it needs memory quadratic in the length.
- The runtime ends the program with `out of memory` when the system refuses more.
- This has to be replaced before NeonMulti can be used for servers or other programs
  that run for long.
