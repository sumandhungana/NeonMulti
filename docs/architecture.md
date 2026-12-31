# Architecture

NeonMulti is built as a hexagonal architecture, also called ports and adapters: the
core knows nothing about languages, LLVM or the command line. Those plug in from the
outside. [ADR 2](adr/0002-hexagonal-architecture.md) gives the reasons.

```text
            adapters                     application            adapters

 neon-cli ------------------------------> Compiler
                                             |
 neon-frontend-java --- Frontend port -----> |
 neon-frontend-go   ---|                     |
 neon-frontend-nir  ---/                     | -- CodeGenerator port --> neon-codegen-llvm
 (python, ...)      --/                      | -- Linker port ---------> neon-linker
                                             | -- Observer port -------> neon-cli (--trace)
                                             v
                                   core: NIR, HIR, ABI
```

## Where is what

```text
crates/
  core/                    The language-independent representations
    neon-nir               NIR: data structures, verifier, text form
    neon-hir               HIR: typed trees that frontends produce, lowering to NIR
    neon-abi               The interface between compiled code and the runtime
  application/
    neon-compiler          The order of the stages, and the ports
  adapters/
    languages/             One crate for each source language
      neon-frontend-java
      neon-frontend-go
      neon-frontend-nir
    backend/
      neon-codegen-llvm    NIR to LLVM IR
      neon-linker          LLVM IR to an executable, using clang
    cli/
      neon-cli             The command line; plugs everything together. Also fetches libraries
  runtime/                 Linked into compiled programs, not part of the compiler
    neon-runtime           Printing, math, errors
    neon-scheduler         Threads and goroutines, and whose turn it is
    neon-gc                The garbage collector
    neon-memory            Memory for managed objects
    neon-platform          Everything that depends on the operating system
```

## Following a program

| Step | Code | Shown by `--trace` as |
|---|---|---|
| Choose the language by file extension | `Compiler::frontend_for`, from the list in `neon-cli/src/languages.rs` | `language Java` |
| Text to syntax tree | `neon-frontend-java`: `lexer.rs`, `parser.rs` | `parse` |
| Class files in archives to the same syntax tree, with bytecode as bodies | `neon-frontend-java`: `bytecode/`, whose `translate.rs` later creates the HIR | `parse` |
| Types and rules of the language; HIR | `neon-frontend-java`: `check.rs` and the files it uses: `classes.rs`, `statements.rs`, `exceptions.rs`, `generics.rs`, `lambdas.rs`, `places.rs`, `calls.rs`, `text.rs`, `values.rs` | `check` |
| Variables to SSA form, exceptions to checks after calls; NIR | `neon-hir`: `lower.rs` | `lower` |
| Check the NIR | `neon-nir`: `verify.rs` | `verify` |
| NIR to LLVM IR; which references the garbage collector must know | `neon-codegen-llvm`: `emit.rs`, `roots.rs` | `llvm` |
| Machine code, linked with the runtime | `neon-linker` | `clang` |

Only the first four rows are specific to a language. `neon-frontend-go` has the same
stages, with exact numbers for constants in `number.rs`.

## Rules

| Layer | May depend on |
|---|---|
| core | core (`neon-nir` on nothing) |
| application | core |
| adapters/languages, adapters/backend | core, application, never each other |
| adapters/cli | everything except the runtime |
| runtime | runtime |

`neon-cli/tests/architecture.rs` checks these rules, so a violation fails the tests.
