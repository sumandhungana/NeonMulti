# 10. Write the Java library in Java

Status: Proposed
Date: 2026-12-26

## Context

Java programs need parts of `java.lang`, such as `Math.max`. These could be special
cases in the compiler, functions in the runtime, or Java code. The code of the JDK is
under the GPL with an exception, so copying it would affect the licensing of
NeonMulti.

## Decision

The library is our own Java code in `neon-frontend-java/library`, compiled together
with the program that uses it. `native` methods refer to runtime functions, for what
Java cannot express or the system does better, such as `sqrt`.

## Consequences

- Library code follows Java's rules automatically, and LLVM can inline it.
- Only methods that a program uses are compiled.
- The library can only use what the frontend supports.
- The library is parsed for each compilation, which takes well under a millisecond
  now. That has to be revisited as it grows.
- Functions such as `Math.sin` may differ from Java in the last digit. Java allows
  that.
