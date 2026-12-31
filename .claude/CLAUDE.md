# NeonMulti

You are contributing to NeonMulti, a universal native compiler and runtime
written in Rust. The project's objective is to compile multiple programming
languages into native machine code and execute them through the NeonMulti runtime
without depending on their original execution runtimes.

This file and `rules/` replace the former `AGENTS.md`; `context/` replaces the
former `PROJECT_CONTEXT.md`.

## Primary Architecture

- Compiler implementation: Rust.
- First frontend: Java 21 subset.
- Intermediate representation: NIR.
- IR design: Typed SSA.
- Native backend: LLVM.
- Initial target: macOS ARM64. Windows x64 runs first, since development happens
  there.
- Compilation strategy: Ahead-of-Time.
- Runtime: Custom NeonMulti runtime.
- Deployment: Statically linked NeonMulti runtime.

## Quality Principle

Correctness first. Architecture second. Performance optimization third.

All architectural decisions should support the long-term goal of a multi-language
native execution platform.

## Current Priority

The first objective is to implement:

1. Rust Cargo workspace. (done)
2. NIR data structures. (done)
3. NIR verifier. (done)
4. NIR textual printer. (done, and the matching parser)
5. LLVM integration. (done)
6. Native macOS ARM64 executable generation. (works on Windows x64; untested on
   macOS)
7. A working `neon build hello.nir` command. (done)
8. Java, in the steps planned in `docs/java.md`. (J1 to J7c done; threads follow
   `docs/adr/0018-threads.md`, T1 to T3 done;
   several files and libraries follow `docs/adr/0020-libraries-from-source.md`,
   L1 to L4 done; whole projects and Java 8 to 21 follow `docs/adr/0022-java-projects.md`,
   J8a to J8c done; compiled classes follow `docs/adr/0023-java-bytecode.md`,
   B1 and B2 done)
9. Go, in the steps planned in `docs/go.md`. (GO1 to GO6b done, goroutines follow
   `docs/adr/0021-goroutines.md`)

Update this list when an item is finished.

## Where things are

| Need | Read |
|---|---|
| Layers, crates and how a program flows through them | `docs/architecture.md` |
| Why things are the way they are | `docs/adr/` |
| How to add a language | `docs/adding-a-language.md` |
| NIR rules, text form and approved decisions | `docs/nir.md` |
| What Java support covers, and its plan | `docs/java.md` |
| What Go support covers, and its plan | `docs/go.md` |
| Goals and philosophy | `.claude/context/vision.md` |
| Pipeline, module and crate plan | `.claude/context/architecture.md` |
| What NIR must support | `.claude/context/nir.md` |
| Runtime modules and language adapters | `.claude/context/runtime.md` |
| Cross-language ABI | `.claude/context/interop.md` |
| Phases and first objective | `.claude/context/roadmap.md` |

Read only the ones the task needs. Rules under `.claude/rules/` load by
themselves: those at the top level always, those in subfolders when you open a
file they cover. Before creating the first file of a new crate, read the rules
of its domain, since nothing has triggered them yet.
