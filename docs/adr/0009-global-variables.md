# 9. Global variables have their own instructions

Status: Proposed
Date: 2026-12-26

## Context

Java's static fields need variables that live as long as the program. NIR could offer
their address and use its instructions for native memory, or have separate
instructions.

## Decision

A module declares globals with a constant initial value. `get_global` and `set_global`
read and write them. Their address is not available.

## Consequences

- Globals can hold managed references later: the garbage collector knows where they
  are. References are not allowed in native memory.
- Initial values that must be computed are up to the frontend. The Java frontend
  generates a function per class, and calls it before the first use of the class as
  Java requires.
- Access from several threads has no rules yet. They have to be defined together with
  threads.
