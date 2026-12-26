# 14. Types are numbered, and virtual calls choose between known methods

Status: Accepted
Date: 2026-12-27

## Context

Inheritance needs to know the class of an object at run time, for `instanceof`, casts
and calls of overridden methods. Runtimes usually give each class a table of function
pointers. NIR has no function pointers so far, and NeonMulti compiles whole programs:
no class can be added later.

## Decision

- Heap types in NIR can have supertypes. Each type gets a number, which the header of
  its objects contains.
- NIR gains `type_of`, `type_index`, `instance_of` and `cast`. A `cast` traps if the
  object does not have the type, so that it stays without undefined behavior. The
  backend omits the check where the types already prove it.
- Frontends generate a function for each overridden method that is called. It compares
  the number of the object's type with those of the known classes and calls the right
  method. If there is only one possible method, it is called directly.
- The compiler tells the runtime the numbers of the types it creates objects of.

## Consequences

- LLVM sees all possible targets of a call. It can inline them, and turns long
  comparisons into jump tables.
- No interface tables are needed, and calls through interfaces cost the same as others.
- The functions grow with the number of classes that override a method. In programs
  with hundreds of them, tables would be smaller and possibly faster. They can be
  introduced later within the generated functions, without affecting anything else.
- Separately compiled libraries of classes are not possible with this approach.
