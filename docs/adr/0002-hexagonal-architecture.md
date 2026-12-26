# 2. Hexagonal architecture

Status: Accepted
Date: 2026-12-26

## Context

The project is about supporting many languages. At first, the compilation pipeline
depended directly on the Java frontend, the LLVM backend and the linker, and all
crates were in one folder. Adding a language meant changing the pipeline, and it was
hard to see which code belonged to which language.

## Decision

The code is divided into core, application and adapters. The application crate,
`neon-compiler`, defines traits for what it needs (ports): `Frontend`,
`CodeGenerator`, `Linker` and `Observer`. Adapters implement them. `neon-cli` is the
only place that knows all adapters and connects them.

Folders mirror the layers, with one crate per language in
`crates/adapters/languages`. A test checks the direction of dependencies.

The runtime is separate from all of this. It is part of compiled programs, not of the
compiler, and shares only a list of functions, `neon-abi`, with it.

## Consequences

- Adding a language touches one new crate and one line in `neon-cli`.
- The pipeline is tested with stand-ins, without clang.
- Each stage reports to the `Observer`, so `--trace` works for every language.
- `neon-abi` lists the runtime's functions but does not contain their code. A test in
  `neon-runtime` keeps the two in agreement.
- Frontends return finished NIR. How they get there is up to them, so the pipeline
  cannot force them to use HIR.
