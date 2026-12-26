# 15. Exceptions are returned and checked, not unwound

Status: Accepted
Date: 2026-12-27

## Context

Java programs throw and catch exceptions, and expect a stack trace. The usual technique
is unwinding: calls cost nothing extra, and a throw walks the native stack with the help
of tables. It needs landing pads in NIR and the backend, a personality function in the
runtime, and works differently on Windows, macOS and Linux. Stack traces would need yet
another way to map addresses to lines, including those of inlined functions.

## Decision

- HIR gains `Throw` and `Try`, which are independent of the source language. NIR does not
  change.
- Lowering keeps the current exception in a global variable. `Throw` sets it and jumps to
  the handler, or returns. After a call, the caller tests the variable. Because the whole
  program is known, this only happens for functions that can end with an exception.
- `Try` catches everything. Frontends test the type and throw again, and turn jumps
  through `finally` into a number that says where to continue.
- Checks that used to end the program, such as those for null, throw as well.
- For stack traces, functions of the program write the line of each call into an array
  before it, if the call can lead to the creation of an exception.

## Consequences

- The same code works on every platform, and LLVM can inline and optimize it.
- Stack traces are complete, including for exceptions that are caught, and match those of
  Java apart from the library's own methods.
- Calls that can throw are slower. Loops over arrays and code with `StringBuilder` took
  between 0 and 20 percent longer in a first measurement, but a tiny recursive method that
  reads an array about 2.5 times as long. Methods that cannot throw are not affected.
- The variable and the array have to become part of each thread once there are threads.
- Only lowering knows the mechanism. It can be replaced by unwinding without changing
  frontends.
