# 17. Free memory with a precise collector that does not move objects

Status: Accepted
Date: 2026-12-27

Replaces ADR 11.

## Context

Memory is never freed. A program that creates and drops 26 million small tree nodes, which
is a quarter of a second of work for Java, uses more than 600 MB. Servers cannot run at all.

A collector has to find every reference that a program can still use. In objects, arrays
and global variables this is easy: the compiler knows their layout, and each header holds
the number of the type. **References in local variables are the hard part**, because LLVM
keeps them in registers and stack slots of its choosing. This choice affects the backend,
the runtime and every later language, so it is the one that is hard to change.

What already helps:

- References have their own type in NIR and their own address space in LLVM IR.
- All managed memory comes from two functions of the runtime.
- Exceptions are returned (ADR 15), so functions only end by returning. Nothing skips code
  that runs at their end.

What limits the choice:

- We use LLVM through text and `clang` (ADR 5). `clang` does not run the LLVM pass that
  prepares code for a precise collector, and the package contains no tool that does.
- `Object.hashCode` is derived from the address, so objects cannot move for now.

## Ways to find references on the stack

**A. Scan the stack for anything that looks like a reference.** Generated code stays as it
is. JavaScriptCore, the engine of Safari, does this. But a number can look like a
reference and keep objects alive, and LLVM does not promise to keep a recognizable
reference to an object that is in use. If it does not, memory in use is freed. That would
be rare, and very hard to find. The stack and registers have to be read in a different way
on each platform.

**B. Keep a separate stack of references.** Functions write the references that they need
after a call to a stack of our own, and remove them when they return. This is exact, uses
only ordinary loads and stores, and is the same on all platforms. It costs time.

**C. Stack maps from LLVM (statepoints).** LLVM records where references are at each call.
This is exact, and allows moving objects. We tested that the bundled `clang` produces such
maps for Windows and macOS, but only for calls that our compiler marks itself. LLVM does
not inline marked calls. The proper order, inlining first, needs an LLVM tool that we do
not ship. Reading the maps also needs code for walking the stack on each platform.

**Reference counting** was not measured. It cannot free objects that refer to each other
in a circle, which Java programs rely on, so it would need a collector in addition.

### Measurements

The code that NeonMulti generates for five programs was changed by a throwaway script and
timed on Windows x64 (best of 7 runs, in milliseconds). No variant frees memory; this is only
the cost of finding references. B includes that only references needed after a call are
kept, and that functions which cannot allocate keep none.

| Program | Today, and A | B | C, at least |
|---|---|---|---|
| Creating trees | 517 | 596 (+15%) | 517 (0%) |
| Text with `StringBuilder` | 120 | 139 (+16%) | 128 (+7%) |
| Streams of numbers | 1105 | 1500 (+36%) | 1302 (+18%) |
| `HashMap` and sorting | 305 | 432 (+42%) | 395 (+30%) |
| Walking a tree, without allocating | 992 | 1617 (+63%) | 985 (0%) |

C is a lower limit: the script only prevented inlining, and did not add the work of
reloading references after each call. A linked list of frames, the usual form of B, was
slower than a contiguous stack in three programs, faster in one, and equal in one.

## Decision

1. **Find references with a separate, contiguous stack (B).** Correctness comes first in
   this project. B is the only choice that is exact, works on all platforms and needs no
   other tools.
2. **Do not move objects.** The collector marks what can be reached and frees the rest.
   Memory is divided into blocks for objects of one size; large objects are separate.
3. **Stop the program while collecting.** There are no threads yet. The stack of
   references belongs to a thread, so that each can have its own later, and the safepoints
   in NIR are where threads will stop.
4. **Collect when memory has doubled** since the last collection, and not below a minimum
   of about 32 MB. Short programs never collect.
5. **The backend does the work, from NIR.** It determines which references are needed
   after a call. Frontends change nothing, so every language gets the collector. The
   compiler gives the runtime a table with the positions of references for each type,
   and one of the global variables with references.

NIR, its text form and the rules for frontends stay the same. The interface between
compiled code and the runtime (`neon-abi`) changes.

## Consequences

- Programs that run for long can work, which nothing else on the plan makes possible.
- Compiled code becomes slower, by 15 to 63% in the programs above. Marking and freeing
  come on top, and have not been measured. Programs that reuse memory can gain some of
  it back, since the system has to provide less.
- Some of the cost can be avoided later, for example by not storing a reference again that
  the caller keeps already. How much that brings has not been measured.
- C can replace B later without changes to NIR, the frontends or the heap. Both need to
  know the same thing: which references are in use at each call. That would make sense once
  we ship an LLVM tool.
- Memory can become fragmented, and new objects are not created as cheaply as today.
- Functions of the runtime that allocate twice must protect the first object. This is the
  most likely source of mistakes there.
- A limit on the stack of references gives a place to detect endless recursion, which
  crashes today.

## How mistakes would be found

A missing reference frees memory that is in use, which may go unnoticed for long. So the
tests get a mode that collects at *every* allocation and overwrites freed memory. All
existing test programs have to print the same in it.

## Steps

| Step | Adds | Finished when |
|---|---|---|
| G1 (done) | Tables of references, and the separate stack | A check that overwrites everything it cannot reach passes for every test program |
| G2 (done) | Marking and freeing | All programs pass in the mode that always collects; a program that allocates 100 GB in total stays small |
| G3 (done) | Speed and limits | The programs above are measured again; running out of memory can be caught |

### Results of G1

The programs above now take 19%, 17%, 20%, 34% and 42% longer, in the order of the table.
How deep programs can recurse did not change. To test the check itself, a script removed
some of the instructions that keep references from ten versions of a program. Without the
check, all ten still printed the right output. The check found the mistake in all of them.

### Results of G2

A program that creates 100 GB of small objects, text, maps and large arrays never uses more
than 38 MB, and one for trees 39 MB instead of over 600 MB.

The three states, timed alternately in one session (best of 12 runs, in milliseconds). The
values for G1 differ from those above by what the computer did at the time:

| Program | Before | G1 | G2 |
|---|---|---|---|
| Creating trees | 522 | 696 (+33%) | 761 (+45%) |
| Text with `StringBuilder` | 116 | 137 (+18%) | 166 (+43%) |
| `HashMap` and sorting | 312 | 413 (+32%) | 470 (+50%) |
| Walking a tree, without allocating | 1046 | 1498 (+43%) | 1479 (+41%) |

### Results of G3

All states timed alternately in one session (best of 6 runs, in milliseconds):

| Program | Before | G2 | G3 | Java 21 |
|---|---|---|---|---|
| Creating trees | 502 | 702 | 264 (-48%) | 180 |
| Text with `StringBuilder` | 114 | 157 | 130 (+14%) | 92 |
| Streams of numbers | 558 | 671 | 566 (+1%) | 169 |
| `HashMap` and sorting | 308 | 454 | 334 (+8%) | 170 |
| Walking a tree, without allocating | 998 | 1416 | 956 (-5%) | 832 |

- Most functions only collect garbage when they create an exception. The backend proves this
  for each function, using the variable for exceptions that code checks after calls anyway.
  Such calls only need the references that the code for exceptions uses.
- Compiled code creates small objects itself, in memory that the runtime prepared.
- References that are not needed any more are removed from the stack before the next call
  that can collect. Without that, a large structure could stay until its function returned.
- Creating an array that there is no memory for throws an `OutOfMemoryError`. That covers
  arrays from about a million elements on. Other objects still end the program, since a check
  after each allocation would make programs larger and slower for a rare case.
- `NEON_MAX_HEAP_MB` limits the memory for objects. There is no limit without it.

Still open: memory for small objects is not returned to the system, endless recursion still
crashes, and the compiler takes about 6% longer for a program with many streams.

## Answers of the project owner

- The loss of speed that comes with B is acceptable for now.
- Programs cannot switch the collector off.
