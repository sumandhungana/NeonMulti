# Java support

`neon run Main.java` compiles Java source to a native executable and runs it. No
JDK is involved at any point.

```text
.java -> tokens -> AST -> HIR -> NIR -> LLVM IR -> clang + neon-runtime -> executable
```

## Setup

- Rust 1.88 or newer. Build with `cargo build --workspace`, which also puts the
  runtime library next to `neon`.
- `clang` on the path, or its location in `NEON_CLANG`. On Windows it must match
  the Rust toolchain: [llvm-mingw](https://github.com/mstorsjo/llvm-mingw) for
  `x86_64-pc-windows-gnu`, or LLVM with the Visual Studio build tools for
  `x86_64-pc-windows-msvc`. Only the first has been tested.

## What works

- Static methods in any number of classes per file: overloading, recursion.
- All eight primitive types, `var` and `final`, every operator on them, implicit
  and explicit conversions, constant expressions.
- `if`, `while`, `do`, `for`, `break` and `continue` with labels, `return`.
- `System.out.print` and `println` of any primitive value, and of text joined
  with `+` directly in the call.
- Java's rules on types, reachability and assignment before use.
- An integer division by zero ends the program like an uncaught exception.

Everything else is reported as "not supported yet" with its position.

## Known differences

- Output is always UTF-8. Java may use another encoding on Windows.
- Errors at run time do not print a stack trace.
- Endless recursion crashes instead of throwing `StackOverflowError`.
- Assignments inside `&&`, `||` and `?:` count as assigning a variable only if
  they always happen, so a few valid programs are rejected.
- The existence of imported classes is not checked.

## Plan

| Step | Adds | Needs first |
|---|---|---|
| J1 (done) | The subset above | - |
| J2 | `switch`, static fields, `Math`, `Integer.MAX_VALUE` and the like | Global variables in NIR |
| J3 | `String` values, arrays, `for` over arrays, program arguments | A managed heap in the runtime; objects and arrays in the LLVM backend |
| J4 | Classes: fields, constructors, instance methods, inheritance, interfaces | Subtyping and virtual calls in NIR |
| J5 | `throw`, `try`, `catch`, stack traces | Unwinding in the runtime and backend |
| J6 | Generics, lambdas, core collections | J4 and J5 |

Until step J3 adds a garbage collector, or an explicit decision to start without
one, nothing allocates managed memory. How to do that is the next decision that
needs approval.

## Testing

The expected output of the programs in `crates/neon-cli/tests/programs` was
printed by `java` itself (OpenJDK 21). To add a program:

```sh
java -Dstdout.encoding=UTF-8 Name.java > Name.out
```

`java` is a reference for tests only. See the `check-workspace` skill for how to
run them.
