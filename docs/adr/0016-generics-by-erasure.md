# 16. Generic code is compiled once, for erased types

Status: Accepted
Date: 2026-12-27

## Context

Generic classes and methods can be compiled once for all type arguments, as Java does, or
once for each combination that a program uses, as Rust and C++ do. The choice shows: Java
programs can mix generic and raw types, and only fail with a `ClassCastException` where a
value of the wrong class is used.

Generic code also relies on arrays: a method that takes a `T[]` has to accept an
`Integer[]`.

## Decision

- Type arguments and variables exist only while the Java frontend checks a program. In
  HIR, a variable is replaced by its first bound, or `Object`.
- Where a member has a more specific type because of type arguments, its value is
  converted with a check. Functions that choose between overriding methods also convert
  the arguments, instead of the bridge methods that Java generates.
- All arrays of objects have elements of type `Object` in NIR, and arrays of a class
  extend those of its supertypes. Reading an element converts it, and writing one checks
  that the array can hold it if it could belong to a subclass.
- NIR only accepts an array type as a supertype if the elements have the same type.

## Consequences

- Programs behave like in Java, including with raw types, and do not grow with the number
  of type arguments.
- Numbers in generic classes are objects, which costs memory and time. Copies for
  primitive types could be added later as an optimization.
- Reading an object from an array costs a comparison more than before.
- A value of a wrong class can be noticed slightly earlier than in Java: when it is read,
  even if it is then only used as an `Object`.
- Inference covers calls whose arguments have types of their own. It is not the complete
  algorithm of Java, and lambdas will need more.
