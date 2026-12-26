# NeonMulti: Architecture

## Initial Technical Decisions

| Component | Decision |
|---|---|
| Project name | NeonMulti |
| Implementation language | Rust |
| Initial language | Java 17 subset |
| Compiler architecture | Multi-frontend |
| Intermediate representation | Custom NIR |
| IR architecture | Typed SSA |
| Native code generation | LLVM |
| Compilation | AOT |
| Initial OS | macOS |
| Initial CPU | ARM64 |
| Executable format | Mach-O |
| Runtime | Custom NeonMulti runtime |
| Deployment | Statically linked NeonMulti runtime |
| JIT | Not included in v0.1 |
| Interpreter | Not included in v0.1 |

macOS system libraries may remain dynamically linked. Static deployment means application code and NeonMulti runtime components are linked into the executable.

## High-Level Architecture

Java Source
    |
    v
Java Frontend
    |
    v
AST
    |
    v
Semantic Analysis
    |
    v
Java HIR
    |
    v
NeonMulti NIR
    |
    v
NIR Optimizer
    |
    v
LLVM Backend
    |
    v
Native Machine Code
    |
    v
Native Linker
    |
    v
Mach-O Executable
    |
    v
NeonMulti Runtime
    |
    v
macOS

Future language frontends will independently translate their language semantics into NIR.

NIR must remain independent of any particular source language, operating system or processor architecture.

## Compiler Architecture

The compiler consists of the following modules:

### Language Frontends
- Java frontend
- Go frontend (future)
- Rust frontend (future)
- Python frontend (future)
- JavaScript frontend (future)

### Compiler Core
- Lexer
- Parser
- AST
- Semantic analyzer
- Type system
- HIR
- NIR
- NIR verifier
- Optimizer
- LLVM code generator
- Native linker

### Compiler Responsibilities

1. Parse source code.
2. Validate language semantics.
3. Resolve types and symbols.
4. Generate HIR.
5. Lower HIR into NIR.
6. Verify NIR correctness.
7. Optimize NIR.
8. Generate native code.
9. Link runtime dependencies.
10. Produce a native executable.

## Repository Architecture

The project uses a Rust Cargo workspace.

Major crates:

- nexus-cli equivalent: neon-cli
- neon-compiler
- neon-frontend-java
- neon-hir
- neon-nir
- neon-optimizer
- neon-codegen-llvm
- neon-linker
- neon-runtime
- neon-memory
- neon-gc
- neon-scheduler
- neon-object
- neon-exceptions
- neon-platform
- neon-stdlib
- neon-telemetry
- neon-abi

All new modules should follow clear ownership and dependency boundaries.

Compiler and runtime crates must not create circular dependencies.
