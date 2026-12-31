# Architecture decision records

An ADR explains one decision that is expensive to change: the situation, the choice
and its consequences. ADRs are not edited when a decision changes. A new one replaces
the old one, whose status then becomes "Replaced by ADR n".

| ADR | Decision | Status |
|---|---|---|
| [1](0001-record-architecture-decisions.md) | Record architecture decisions | Accepted |
| [2](0002-hexagonal-architecture.md) | Hexagonal architecture | Accepted |
| [3](0003-nir-typed-ssa-with-block-parameters.md) | NIR is typed SSA with block parameters | Accepted |
| [4](0004-no-undefined-behavior-in-nir.md) | NIR has no undefined behavior | Accepted |
| [5](0005-llvm-through-text-and-clang.md) | Use LLVM through text and clang | Accepted |
| [6](0006-windows-first.md) | Run on Windows x64 first | Accepted |
| [7](0007-java-from-source.md) | Compile Java from source, not bytecode | Accepted |
| [8](0008-shared-hir.md) | One HIR for all frontends | Accepted |
| [9](0009-global-variables.md) | Global variables have their own instructions | Accepted |
| [10](0010-java-library-in-java.md) | Write the Java library in Java | Accepted |
| [11](0011-allocate-without-freeing.md) | Allocate managed memory without freeing it, for now | Replaced by ADR 17 |
| [12](0012-strings-are-arrays.md) | Strings are arrays of UTF-16 code units | Accepted |
| [13](0013-objects-as-structures.md) | Objects are structures that begin with a header | Accepted |
| [14](0014-types-and-virtual-calls.md) | Types are numbered, and virtual calls choose between known methods | Accepted |
| [15](0015-exceptions-by-checking.md) | Exceptions are returned and checked, not unwound | Accepted |
| [16](0016-generics-by-erasure.md) | Generic code is compiled once, for erased types | Accepted |
| [17](0017-garbage-collection.md) | Free memory with a precise collector that does not move objects | Accepted |
| [18](0018-threads.md) | Threads take turns at first, and only programs with threads pay for them | Accepted |
| [19](0019-go.md) | Go values are taken apart, and goroutines get stacks of their own | Accepted |
| [20](0020-libraries-from-source.md) | Programs have several files, and libraries are compiled from source | Accepted |
| [21](0021-goroutines.md) | Goroutines are fibers with stacks of a fixed size | Accepted |
| [22](0022-java-projects.md) | Java projects run by their folder, and are supported in steps up to databases and HTTP | Proposed |
| [23](0023-java-bytecode.md) | The Java frontend also reads bytecode | Accepted |

"Proposed" decisions are implemented, but the project owner has not confirmed them.

## Template

```markdown
# n. Title

Status: Proposed | Accepted | Replaced by ADR n
Date: YYYY-MM-DD

## Context
## Decision
## Consequences
```
