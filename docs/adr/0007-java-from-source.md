# 7. Compile Java from source, not bytecode

Status: Accepted
Date: 2026-12-26

## Context

Java could be read as source code, or as the bytecode that `javac` produces. Bytecode
would cover more of the language sooner.

## Decision

The frontend reads `.java` files, with its own lexer, parser and type checker.

## Consequences

- No JDK is needed to compile Java programs.
- The frontend is a model for languages that have no bytecode.
- Java's typing rules have to be implemented exactly. Tests compare programs with
  what `java` prints, and a JDK is needed to create such tests.
- Libraries that exist only as `.jar` files cannot be used.
