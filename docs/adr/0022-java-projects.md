# 22. Java projects run by their folder, and Java grows in steps up to databases

Status: Proposed
Date: 2026-12-30

## Context

The project owner asked for complete Java before other languages: programs with create, read,
update and delete operations in several packages, with a `pom.xml` or a build file of Gradle, and
existing projects for JDK 8, 11 and 21.

A program of this kind in the layout of Maven, written for Java 8, already printed the same as with
`java`. But only if the file with `main` was named: `neon run .` and `neon run pom.xml` were errors.
27 short programs then tested one feature each. 25 failed:

| Reason | Features |
|---|---|
| Language | `sealed`, patterns for types and records in `switch`, `assert`, `<>` with anonymous classes, `_` |
| Everyday classes | `CharSequence`, `StringBuffer`, `Vector`, `EnumMap`, `Properties`, `UUID`, `Base64`, `String.getBytes`, `List.getFirst`, `TreeMap.headMap`, virtual threads, `Logger` |
| Files | `Files`, `Path`, `FileReader`, `FileWriter` |
| Dates | `LocalDate`, `LocalDateTime`, `SimpleDateFormat` |
| Databases | `java.sql` |

## Decision

1. **A folder or a build file is a program.** `neon-cli` finds the first file: that of the main
   class in the build file, or the only one that can start a program. Whether a file can is a
   question to the frontend, the new method `can_start` of its port, so only the frontend knows
   Java. The frontend still receives a single file and finds the others as before.
2. **Build files of Gradle are read, not run.** This changes item 7 of
   [ADR 20](0020-libraries-from-source.md). Only fixed ways to write a library are understood.
   Everything else in `dependencies` is an error with its line, so no library is left out
   silently.
3. **There is one Java,** whatever version a project names. Java 21 compiles nearly all code for
   older versions. Its rules apply, and the output is compared to that of Java 21.
4. **The rest follows in the steps J8c to J8h** of [java.md](../java.md), in the order in which
   programs need them.
5. **Reflection stays unsupported,** as decided in ADR 20.

## Consequences

- Projects without a framework run unchanged if the library has the classes that they use.
- Spring, Hibernate, Jakarta EE and Lombok do not run, so typical web projects do not either. They
  find classes by reflection, create code while they run, or change the compiler. `neon run`
  says so if a project names one of them and does not compile.
- `neon run` without arguments is not an error anymore.
- Projects that use a removed part of old JDKs, such as `javax.xml.bind`, fail as with Java 21.
- Few libraries of code from before Java 9 use names that are now words of the language, such as
  `_` or `enum`. They are rejected as with `javac` 21.

## Notes on J8c

- `String` implements `CharSequence` in the way it already implemented `Comparable`: the compiler
  knows it, and calls through the interface find the methods for strings.
- `EnumMap`, `EnumSet.allOf` and `getEnumConstants` need the constants of an enum given only its
  class. The compiler writes a function that knows them for the enums whose class a program can
  get. Asking for a class still does not initialize it, as in Java.
- `UUID.randomUUID` and `SecureRandom` get their numbers from the operating system through the new
  runtime function `neon_java_random`. If that fails, the program ends instead of using others.
- Java 21 agrees with the results of 600 random sequences of changes to lists and to views of
  sorted maps, and with all of about 59,000 short sequences of bytes that were decoded, most of
  them not valid.

## Open question

JDBC drivers are the obstacle for J8f, not the interfaces of `java.sql`. Drivers are found by
reflection, and those for SQLite contain native code. The choices are a driver of our own in the
Java library that speaks the protocol of MySQL or PostgreSQL, or SQLite linked into the runtime.
This is hard to change later, so it needs the approval of the project owner before J8f.

## Alternatives

- **Running Gradle or Maven:** exact, but both need a JDK.
- **Passing the version of Java to the frontend:** it could reject newer features, but that only
  helps to write code for other compilers.
