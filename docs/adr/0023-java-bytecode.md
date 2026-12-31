
# 23. The Java frontend also reads bytecode

Status: Accepted
Date: 2026-12-31

Adds to [ADR 7](0007-java-from-source.md) and [ADR 20](0020-libraries-from-source.md).
Java source code is still compiled as before.

## Context

The project owner wants to run existing Java projects without changing their code. The example is
the backend of a point-of-sale system with Micronaut, Lombok, Netty and R2DBC.

Its source code is not the whole program. Lombok and Micronaut add code while `javac` runs, so the
missing part exists only as bytecode. The same is true of libraries that publish no sources, or are
written in Kotlin or Scala. ADR 7 named this price, and ADR 20 left room for reading `.class` files.

### Measurements

All classes in the archive of that backend, with its libraries, and those of the module `java.base`
of OpenJDK 21, for comparison. This counts what the code contains, not what runs.

| | Backend | `java.base` |
|---|---|---|
| Classes | 15,696 | 7,548 |
| Methods with code | 133,818 | 62,369 |
| Methods with loops that have several entries (irreducible) | 0 | 0 |
| Methods where ranges of exception handlers cross | 0 | 0 |
| Methods with `jsr`, from before Java 6 | 0 | 0 |
| Native methods | 358 | 749 |
| Uses of `invokedynamic` | 11,116 | 2,103 |
| Calls of `Class.forName` | 107 | 107 |
| Calls of `Method.invoke` and `Constructor.newInstance` | 144 | 86 |
| Calls of `ServiceLoader.load` | 24 | 27 |

- **Control flow is not the obstacle that it seemed to be.** HIR only has structured statements,
  while bytecode jumps freely. But all loops and handlers in 196,000 methods fit into what HIR has.
  The check was tested with methods made by hand that do not. Kotlin's coroutines were not measured,
  and may differ.
- **`invokedynamic` is nearly always one of a few known cases.** In the backend, 6,547 are lambda
  expressions, 2,669 join strings and 1,814 are methods of records. The other 86 belong to Groovy.
  `java.base` also has 39 for patterns in `switch`.
- **The library is the obstacle.** The backend's archive mentions `java.time` in 531 classes,
  `javax.net.ssl` in 152, `javax.crypto` in 107 and `java.nio.channels` in 92. We have none of them.

## Decision

1. **Bytecode is a second input of `neon-frontend-java`,** not a frontend of its own, as ADR 20
   suggested. Both need the same classes, the same library and the same rules for calls, exceptions
   and initialization. Adapters must not depend on each other, so two crates would mean two
   copies. A class can come from either form, and each can use the other.
2. **`neon run app.jar` runs an archive** that names its `Main-Class`. `.class` files and archives
   in `libs` provide classes for which there is no source code. If there is, it is preferred, since
   messages can then point to it.
3. **No JVM is involved** when NeonMulti compiles or runs a program. Whoever builds the archive still
   needs a JDK, and Maven or Gradle. `neon` never starts them.
4. **Bytecode becomes HIR.** Places on the operand stack become local variables, and loops and
   branches are found from the order in which blocks dominate each other. HIR and NIR gain nothing
   for this. Methods that do not fit are reported as not supported.
5. **Bytecode is not trusted.** The frontend determines the types of all values itself, which old
   versions of the format need anyway. What contradicts them is an error, not undefined behavior.
   Checks for `null`, bounds and casts are generated as for source code.
6. **Known forms of `invokedynamic` are translated directly:** those of `LambdaMetafactory`,
   `StringConcatFactory`, `ObjectMethods` and `SwitchBootstraps`. Others are not supported. Method
   handles are not implemented for them.
7. **What is not supported follows ADR 20:** it is an error if the program calls it itself. In
   code that is only reachable, it throws an `Error` when it runs, and `--trace` lists it.
8. **Class files up to version 65 (Java 21) are read.** In archives with code for several versions,
   that for the newest one up to 21 counts.
9. **Reflection, the sources of missing JDK classes, and sockets are not decided here.** Each needs
   an ADR of its own. Until then, the answers in ADR 20 and 22 stay: frameworks do not run.

## Consequences

- Lombok and other tools that generate code work, as long as the result needs no reflection.
- Libraries without sources, and simple ones in Kotlin or Scala, become possible.
- **The backend does not run after these steps.** They are necessary for it, but not sufficient; see
  [below](#what-the-backend-needs-afterwards).
- Classes in the frontend borrow from the syntax tree of their source code today. That has to
  become independent of it, which is the largest change to existing code.
- `Source` and `Files` only hand over text. They need a way to hand over bytes, which changes the
  port for all frontends a little.
- Bytecode names methods with exact types. Our library must have the same ones, and the same
  superclasses. `Stream` is an abstract class here, so classes that implement it fail, and
  `Hashtable` has another superclass than in Java.
- Error messages name the class and method, and the line only if the archive contains lines.
- Generic types are mostly gone in bytecode. Since ADR 16 erases them too, this costs nothing.
- Large archives test the limits of compiling whole programs. Only code that can be reached is
  compiled, but virtual calls (ADR 14) reach a lot of it. Time and size have to be measured.
- Archives can contain code under any license, which applies to the executable as well.

## Alternatives

- **Starting `java` or Gradle from `neon`:** the backend would run today, but on the JVM. Rule 6 of
  the architecture forbids that, and nothing would be gained over using them directly.
- **Running annotation processors ourselves:** Lombok changes the inside of `javac`, and those of
  Micronaut need most of the JDK. Both would first have to run in NeonMulti.
- **Rebuilding what Lombok and Micronaut generate:** a copy of each tool, for every version.
- **A crate of its own for bytecode, with a shared crate for classes and the library:** cleaner on
  paper, but it splits the Java frontend along a line that nothing else needs. It stays possible.
- **Turning bytecode back into Java source code:** our parser and checker could stay as they are.
  But not all bytecode can be written as Java, and types would be guessed twice.
- **Jumps in HIR, or creating NIR directly:** more general, but it duplicates how exceptions,
  threads and SSA form are handled. The measurements show no need for it.

## Steps

| Step | Adds | Finished when |
|---|---|---|
| B1 (done) | Bytes in the ports; reading class files; static methods, numbers, strings, branches and loops; `neon run app.jar` | An archive with a program that calculates and prints runs like with `java` |
| B2 (done) | Objects, arrays, fields, virtual calls, exceptions, `synchronized`, initialization of classes | The programs in `tests/programs` that need no `invokedynamic` print the same from bytecode |
| B3 | The known forms of `invokedynamic` | All other programs in `tests/programs` do so as well |
| B4 | Archives in `libs`, mixed with source code; `neon fetch` for libraries without sources | A program in source form uses a library that exists only as bytecode |
| B5 | Measurements of time and size with a large archive; fixes for the worst | A plain Java project with Lombok runs from its archive |

The existing test programs come with the output of `java`, so they test bytecode as they are. Damaged
and contradictory class files need tests of their own from B1 on.

**B1 is also the test of this decision.** If translating to HIR turns out not to work, this ADR is
changed before B2 begins.

### Notes on B1

- Translating to HIR works, so the decision stands. Its lowering and NIR did not change at all.
- Classes did not have to become independent of the syntax tree. The frontend turns a class file into
  the same declarations as the parser, with bytecode as the bodies of methods. So names, access,
  overriding and initialization are the same code for both.
- Blocks are placed as in "Beyond Relooper" (Ramsey, 2022), except that what follows a loop does not
  end up within it. Statements are nested up to 200 deep, which 2,000 `if` statements or 400 loops in
  a row do not come near. A `switch` with 1,000 cases that continue into each other exceeds it.
- Static fields and the initialization of classes came along, since a class must not be used without
  it. Creating objects, their fields and arrays are left for B2.
- The class with `main` is held to the rules for the program itself: anything unsupported in what
  it runs is an error. All other classes count as libraries.
- `java` agrees with 400 random methods, each called seven times, from class files for Java 8, 11, 17
  and 21, and with every form of the instructions that copy values on the stack. 3,000 damaged class
  files led to errors or to valid NIR.
- The archive of the backend is read in 1.0 s and checked in 2.5 s, in a build for development. It
  stops at `Application.class` in its `main`, as expected.
- Text is printed through the class `PrintStream` of our library, not directly as in source code.
  This is slower.

### Notes on B2

- Every block with handlers gets a `try` of its own in HIR, whose handler jumps to where the code
  continues. So ranges of handlers never have to be put into each other.
- An object whose constructor has not run is tracked separately from others, so nothing else can use
  it. A string is only created when its constructor runs, since ours cannot change.
- A handler for a class that does not exist is left out, because nothing can throw it. `javac` relies
  on this for `switch` with enums.
- `javac` adds methods that only call another one with the same name and parameters, for other result
  types. These are dropped, since our methods are not told apart by their results.
- Where Java has a method for each number of arguments and our library one for any number, as for
  `List.of`, the call collects its arguments in an array.
- Enums keep their meaning for the library, such as for `EnumMap`. Records are classes like others.
- All 18 programs of the tests that need no `invokedynamic` print the same as from source code, and
  two more end with the same stack traces. `java` also agrees with 300 random methods with nested
  `try`, objects, arrays and locks. 6,000 damaged class files led to errors or to valid NIR.
- The archive of the backend now becomes an executable that starts. It ends in the initialization of
  `io.micronaut.runtime.Micronaut`, because the class `InheritableThreadLocal` is missing.

### What the backend needs afterwards

In this order, each with an ADR of its own:

1. **The missing classes of the JDK.** Our library is written by hand (ADR 10), with about 14,000
   lines. The alternative is to compile OpenJDK's classes, with replacements for native methods.
2. **Reflection for what is known while compiling:** `Class.forName`, `ServiceLoader`, resources, and
   creating objects by class. This reverses part of ADR 20.
3. **Sockets that do not block,** TLS, and access to memory as Netty uses it.
4. **Threads at the same time** (T4 of [ADR 18](0018-threads.md)), for speed.
5. Netty, a small Micronaut application, R2DBC with PostgreSQL, and then the backend.

This is far more work than B1 to B5, and it is not certain that all of it succeeds.

## Questions for the project owner

1. **Is bytecode wanted at all?** It is a second form of input that has to be maintained.
2. **When?** The suggestion is B1 next, since it is small and answers the largest technical question,
   and then to choose between B2 and J8d. Files, dates and sockets (J8d to J8g) are needed for both.
3. **Are frameworks a goal again?** ADR 20 says that they stay out of reach. Without them, B1 to B5
   are still useful, but not for the backend.
4. **May code from OpenJDK become part of NeonMulti?** It would save a lot of work. Its license is
   GPL 2, mostly with the Classpath Exception, while NeonMulti uses MIT. This needs a careful
   look at the license before any code is copied, and an answer only after B5.
