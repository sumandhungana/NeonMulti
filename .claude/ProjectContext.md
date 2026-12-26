# NeonMulti — Project Context

**Project:** NeonMulti  
**Version:** 0.1.0  
**Category:** Universal Native Compiler and Runtime  
**Implementation Language:** Rust  
**Initial Source Language:** Java  
**Initial Platform:** macOS ARM64 (Apple Silicon)  
**Compilation Strategy:** Ahead-of-Time (AOT)  
**Native Backend:** LLVM  
**Intermediate Representation:** Neon Intermediate Representation (NIR)

---

## 1. Project Vision

NeonMulti is a universal native compiler and runtime designed to support multiple programming languages through a shared compilation infrastructure and native execution environment.

The objective is to allow developers to write applications using languages such as:

- Java
- Go
- Rust
- Python
- JavaScript
- Other future programming languages

These applications should compile into native machine code and execute without requiring their original language runtimes.

NeonMulti will provide its own:

- Compiler infrastructure
- Language frontends
- Intermediate representation
- Native code generation
- Runtime environment
- Memory management
- Garbage collection
- Task scheduler
- Concurrency primitives
- Object management
- Native operating system integration
- Networking and I/O
- Cross-language interoperability

The long-term goal is to create one unified native execution platform capable of supporting multiple programming languages.

## 2. Core Philosophy

NeonMulti is not a wrapper around existing language runtimes.

It aims to replace the execution responsibilities of existing runtimes with its own native runtime.

Examples:

- Replace JVM execution with NeonMulti runtime.
- Replace Go runtime scheduling with NeonMulti scheduling.
- Replace Python interpreter execution with native compilation and NeonMulti runtime services.
- Replace JavaScript engine execution with native compilation and NeonMulti runtime services.

Language semantics and compatibility must be preserved even when the underlying execution implementation is different.

## 3. Initial Technical Decisions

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

## 4. High-Level Architecture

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

## 5. Compiler Architecture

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

## 6. NeonMulti Runtime

The runtime is an independent subsystem responsible for application execution.

### Runtime modules

- Runtime Core
- Memory Manager
- Garbage Collector
- Object Runtime
- Task Scheduler
- Synchronization
- Exception Engine
- Native I/O
- Networking
- Foreign Function Interface
- Telemetry and Monitoring
- Platform Abstraction

### Runtime Philosophy

The runtime should provide common execution services while allowing language-specific semantic adapters.

For example:

- Java adapter: Java object and exception semantics.
- Go adapter: Goroutine and channel semantics.
- Rust adapter: Ownership and borrowing semantics.
- Python adapter: Dynamic object semantics.
- JavaScript adapter: ECMAScript object and asynchronous execution semantics.

A shared scheduler does not mean that all languages must have identical concurrency behavior.

## 7. Neon Intermediate Representation (NIR)

NIR is the central contract between language frontends and native code generation.

Requirements:

- Typed representation.
- SSA-based data flow.
- Control-flow graph.
- Basic blocks.
- Explicit function calls.
- Explicit memory operations.
- Managed object references.
- Runtime operations.
- Source-location metadata.
- Versioned serialization.
- Independent verification.

The initial instruction set includes:

- Constants
- Arithmetic
- Comparisons
- Branches
- Function calls
- Return
- Memory allocation
- Memory access
- Object creation
- Field access
- Array operations
- Runtime calls
- GC safepoints

Future NIR versions will introduce task, channel, atomic and synchronization operations.

## 8. Cross-Language Interoperability

NeonMulti must allow modules written in different languages to communicate inside one native process.

Initial interoperability design:

- Stable native ABI.
- Shared primitive representations.
- Opaque object handles.
- Explicit string ownership.
- Typed buffer interfaces.
- Error boundaries.
- Callback support.
- Generated language bindings.

Cross-language object sharing must respect each language's memory and lifetime semantics.

The initial interoperability boundary will use a C-compatible ABI.

## 9. Repository Architecture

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

## 10. Development Roadmap

### Phase 1: Compiler Foundation
- Cargo workspace.
- NIR data structures.
- NIR verifier.
- NIR textual representation.
- LLVM integration.
- macOS ARM64 code generation.
- Native linking.

### Phase 2: Runtime Foundation
- Runtime initialization.
- Native allocator.
- Printing.
- Error handling.
- Platform abstraction.
- Object metadata.

### Phase 3: Java Frontend
- Lexer.
- Parser.
- AST.
- Type checker.
- Java HIR.
- HIR-to-NIR lowering.
- Initial Java standard-library compatibility.

### Phase 4: Complete Native Pipeline
- Java-to-NIR.
- NIR optimization.
- LLVM generation.
- Native linking.
- CLI build and run commands.

### Phase 5: Memory Management
- Managed heap.
- Object allocation.
- Stack maps.
- GC root registration.
- Precise garbage collection.

### Phase 6: Runtime Concurrency
- Native threads.
- Lightweight tasks.
- M:N scheduler.
- Synchronization.
- Async I/O.

### Phase 7: Multi-Language Support
- Rust frontend.
- Go frontend.
- Java compatibility expansion.
- Python frontend.
- JavaScript frontend.
- Cross-language execution.

## 11. Development Rules

1. Use Rust for compiler and runtime implementation.
2. Keep compiler modules independently testable.
3. NIR must not contain language-specific syntax.
4. Keep OS-specific functionality behind platform interfaces.
5. Do not introduce existing language runtimes as execution dependencies.
6. Do not implement full language compatibility prematurely.
7. Every compiler stage must have tests.
8. Verify NIR before generating machine code.
9. Preserve source locations for diagnostics.
10. Document architectural decisions.
11. Prioritize correctness before optimization.
12. Avoid unnecessary dependencies.
13. Use benchmarks to validate performance decisions.
14. Maintain backward compatibility for published NIR and ABI versions.

## 12. First Development Objective

The first engineering objective is:

**Compile a manually constructed NIR program into a native macOS ARM64 executable and execute it without an existing language runtime.**

Expected command:

    neon build hello.nir

Expected execution:

    ./hello

Expected output:

    Hello NeonMulti

Once this pipeline works, implement the Java frontend as the first NIR producer.

## 13. Long-Term Objective

NeonMulti aims to become a universal native compilation and execution ecosystem.

The final vision is that developers can combine multiple programming languages within one application, compile the application into native machine code and execute it using a unified runtime.

NeonMulti should own the execution infrastructure rather than depend on the original language runtimes.

**Build one runtime. Support multiple languages. Execute natively.**