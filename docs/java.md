# Java support

`neon run Main.java` compiles Java source to a native executable and runs it. No
JDK is involved at any point.

```text
.java -> tokens -> AST -> HIR -> NIR -> LLVM IR -> clang + neon-runtime -> executable
```

To install and use it, see [getting-started.md](getting-started.md).

## What works

- Static methods in any number of classes per file: overloading, recursion.
- Static fields, with initial values and the order in which Java initializes classes.
- All eight primitive types, `var` and `final`, every operator on them, implicit
  and explicit conversions, constant expressions.
- `if`, `while`, `do`, `for`, `break` and `continue` with labels, `return`.
- `switch` as a statement and as an expression, with `:` and `->`, on `int`, `short`,
  `byte` and `char`.
- From `Math`: `abs`, `max`, `min`, `signum`, `floor`, `ceil`, `rint`, `round`, `sqrt`,
  `cbrt`, `pow`, `exp`, `log`, `log10`, the trigonometric functions, `floorDiv`,
  `floorMod`, `toRadians`, `toDegrees`, `PI` and `E`.
- `MIN_VALUE`, `MAX_VALUE`, `SIZE` and `BYTES` of the wrapper classes; `max`, `min` and
  `sum` of `Integer` and `Long`; the special values and checks of `Float` and `Double`.
- `System.out.print` and `println` of any primitive value, and of text joined
  with `+` directly in the call.
- Java's rules on types, reachability and assignment before use.
- An integer division by zero ends the program like an uncaught exception.

Everything else is reported as "not supported yet" with its position.

## Known differences

- Output is always UTF-8. Java may use another encoding on Windows.
- Errors at run time do not print a stack trace. An error while a class is initialized
  is not wrapped in `ExceptionInInitializerError`.
- Trigonometric functions, `exp`, `log`, `cbrt` and `pow` can differ in the last digit,
  which Java permits.
- Endless recursion crashes instead of throwing `StackOverflowError`.
- Assignments inside `&&`, `||` and `?:` count as assigning a variable only if
  they always happen, so a few valid programs are rejected.
- The existence of imported classes is not checked.

## Plan

| Step | Adds | Needs first |
|---|---|---|
| J1 (done) | Static methods, primitive types, control flow, printing | - |
| J2 (done) | `switch`, static fields, `Math`, `Integer.MAX_VALUE` and the like | Global variables in NIR |
| J3 | `String` values, arrays, `for` over arrays, program arguments | A managed heap in the runtime; objects and arrays in the LLVM backend |
| J4 | Classes: fields, constructors, instance methods, inheritance, interfaces | Subtyping and virtual calls in NIR |
| J5 | `throw`, `try`, `catch`, stack traces | Unwinding in the runtime and backend |
| J6 | Generics, lambdas, core collections | J4 and J5 |

Until step J3 adds a garbage collector, or an explicit decision to start without
one, nothing allocates managed memory. How to do that is the next decision that
needs approval.

## Testing

The expected output of the programs in `crates/adapters/cli/neon-cli/tests/programs` was
printed by `java` itself (OpenJDK 21). To add a program:

```sh
java -Dstdout.encoding=UTF-8 Name.java > Name.out
```

`java` is a reference for tests only. See the `check-workspace` skill for how to
run them.
