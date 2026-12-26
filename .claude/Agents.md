# AGENTS.md — NeonMulti Engineering Rules

## Project Identity

You are contributing to NeonMulti, a universal native compiler and runtime written in Rust.

The project's objective is to compile multiple programming languages into native machine code and execute them through the NeonMulti runtime without depending on their original execution runtimes.

## Primary Architecture

- Compiler implementation: Rust.
- First frontend: Java 17 subset.
- Intermediate representation: NIR.
- IR design: Typed SSA.
- Native backend: LLVM.
- Initial target: macOS ARM64.
- Compilation strategy: Ahead-of-Time.
- Runtime: Custom NeonMulti runtime.
- Deployment: Statically linked NeonMulti runtime.

## Mandatory Architecture Rules

1. Never make the compiler depend directly on Java-specific runtime behavior.
2. Keep NIR language-independent.
3. Keep the runtime independent of the compiler frontend.
4. Keep OS-specific functionality inside neon-platform.
5. Do not introduce circular crate dependencies.
6. Do not use JVM, Go runtime or Python interpreter as execution dependencies.
7. Do not replace the custom runtime with an existing language runtime.
8. Use the native ABI for cross-language interoperability.
9. Preserve language semantics when lowering into NIR.
10. Verify NIR before LLVM code generation.

## Rust Engineering Rules

- Prefer clear, maintainable Rust.
- Use explicit error types.
- Avoid unnecessary cloning.
- Avoid unsafe Rust unless required for a documented low-level operation.
- Encapsulate unsafe code behind safe interfaces.
- Keep public APIs documented.
- Use meaningful type names.
- Avoid overly generic abstractions.
- Add unit tests for every compiler stage.
- Run cargo fmt, cargo clippy and cargo test.

## Compiler Rules

Every compilation stage must have a clear input and output.

Java source -> AST -> HIR -> NIR -> Optimized NIR -> LLVM IR -> Native Executable.

Do not skip compiler stages or directly generate machine code from Java parsing logic.

## Runtime Rules

- Memory ownership must be explicit.
- Managed references must be GC-aware.
- Runtime APIs must have stable contracts.
- Never treat managed object references as ordinary pointers.
- Runtime errors must not rely on Rust panics.
- Scheduler and GC must be designed for future concurrency.
- All platform operations must have clear boundaries.

## Development Rules

Before implementing a feature:

1. Understand the existing architecture.
2. Identify affected crates.
3. Check existing interfaces.
4. Define the implementation plan.
5. Implement the smallest correct solution.
6. Add tests.
7. Run workspace validation.
8. Update relevant documentation.

Do not introduce unrelated refactoring.

Do not claim a feature is implemented unless it compiles and its tests pass.

## Current Priority

The first objective is to implement:

1. Rust Cargo workspace.
2. NIR data structures.
3. NIR verifier.
4. NIR textual printer.
5. LLVM integration.
6. Native macOS ARM64 executable generation.
7. A working `neon build hello.nir` command.

Do not start full Java compatibility before the native NIR execution pipeline works.

## Quality Principle

Correctness first. Architecture second. Performance optimization third.

All architectural decisions should support the long-term goal of a multi-language native execution platform.