# Architecture rules

These are mandatory.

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
11. Maintain backward compatibility for published NIR and ABI versions.
12. Follow the hexagonal architecture in `docs/architecture.md`: core knows no
    adapter, adapters do not know each other, and only `neon-cli` connects them.
