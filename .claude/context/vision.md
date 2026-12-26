# NeonMulti: Vision

**Project:** NeonMulti  
**Version:** 0.1.0  
**Category:** Universal Native Compiler and Runtime  
**Implementation Language:** Rust  
**Initial Source Language:** Java  
**Initial Platform:** macOS ARM64 (Apple Silicon)  
**Compilation Strategy:** Ahead-of-Time (AOT)  
**Native Backend:** LLVM  
**Intermediate Representation:** Neon Intermediate Representation (NIR)

## Project Vision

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

## Core Philosophy

NeonMulti is not a wrapper around existing language runtimes.

It aims to replace the execution responsibilities of existing runtimes with its own native runtime.

Examples:

- Replace JVM execution with NeonMulti runtime.
- Replace Go runtime scheduling with NeonMulti scheduling.
- Replace Python interpreter execution with native compilation and NeonMulti runtime services.
- Replace JavaScript engine execution with native compilation and NeonMulti runtime services.

Language semantics and compatibility must be preserved even when the underlying execution implementation is different.

## Long-Term Objective

NeonMulti aims to become a universal native compilation and execution ecosystem.

The final vision is that developers can combine multiple programming languages within one application, compile the application into native machine code and execute it using a unified runtime.

NeonMulti should own the execution infrastructure rather than depend on the original language runtimes.

**Build one runtime. Support multiple languages. Execute natively.**
