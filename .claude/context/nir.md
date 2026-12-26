# NeonMulti: NIR requirements

## Neon Intermediate Representation (NIR)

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
