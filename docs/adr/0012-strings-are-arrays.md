# 12. Strings are arrays of UTF-16 code units

Status: Accepted
Date: 2026-12-27

## Context

Java defines strings by their UTF-16 code units: `length`, `charAt` and `hashCode`
count them, and halves of characters can stand alone. NIR should not contain the
string type of one language.

## Decision

A Java string is a managed array of 16-bit integers, with a heap type of its own named
`String`. Literals are constant arrays in the executable, which the new instruction
`data_array` refers to. The methods of `String` are Java code in the library, as
decided in ADR 10.

## Consequences

- NIR gains constant arrays, which other languages can use for their literals, but no
  strings.
- Text without characters beyond Latin-1 takes twice the memory it does in Java.
- Equal literals are the same object, as Java requires.
- Once there are classes and `Object`, strings need a type that can be recognized at
  run time. The header has room for that.
- Languages with UTF-8 strings, such as Go and Rust, will use arrays of bytes.
  Exchanging text between languages needs a conversion.
