# 13. Objects are structures that begin with a header

Status: Accepted
Date: 2026-12-27

## Context

Classes need objects in memory. Inheritance, interfaces and `instanceof` follow in the
next step and need to find out the class of an object at run time. The garbage
collector will need to find the references in an object.

## Decision

An object is laid out like a C structure: a header of 8 bytes, then the fields in the
order of their declaration, aligned as the platform does for C. The backend leaves the
layout to LLVM, and asks it for the size.

Methods and constructors are ordinary functions whose first parameter is the object.
Creating an object allocates memory filled with zeros and then calls the constructor,
which first assigns the initial values of the fields.

References are checked for null in code that the frontend generates, because the error
is specific to the language. NIR's own checks remain; LLVM removes them where the first
one makes them redundant.

## Consequences

- LLVM can inline methods and often removes the checks altogether.
- Fields are not reordered to save space, so `boolean, long, boolean` takes 24 bytes in
  addition to the header.
- Subclasses can append their fields to those of the superclass, so that code for the
  superclass works on their objects.
- The header has room for one pointer, which will refer to a description of the class:
  its superclass, its methods and where its references are.
