# 18. Threads take turns at first, and only programs with threads pay for them

Status: Accepted
Date: 2026-12-27

## Context

Many Java programs use threads. Nearly everything that NeonMulti generates assumes that
there is only one:

- the stack of references for the garbage collector, and the memory where compiled code
  creates objects (ADR 17),
- the variables for the current exception and for the calls in a stack trace (ADR 15),
- static variables, the initialization of classes, and the library.

The collector also has to stop all other threads at points where it knows their references.
NIR has safepoints in loops for this, which generate no code yet.

What helps:

- NeonMulti compiles whole programs. It knows whether a program can start a thread.
- Objects do not move, so their address can identify them for `synchronized`.
- LLVM has accesses to memory for Java's rules on data races (`unordered`). Tests with the
  bundled `clang` show that a single one compiles to the same instruction as an ordinary
  one, for Windows and macOS.

## Ways to run threads

In both, each Java thread is a thread of the operating system, as in Java 17.

**A. Threads take turns.** Only one runs compiled code at a time. It lets others continue at
safepoints after a few milliseconds, and whenever it waits, sleeps or reads input. Global
state is exchanged when the turn changes. Python worked like this for decades. Programs do
several things at once, but do not get faster with more processors.

**B. Threads run at the same time.** Every piece of state belongs to a thread, objects are
created in separate memory for each, and all accesses to memory follow the rules for data
races. Programs can use all processors.

Everything that Java promises about threads holds for both. A allows fewer orders of
events than B, all of which are valid.

### Measurements

The code for five programs with one thread was changed by a prototype and timed on Windows
x64 (best of 5 runs, in milliseconds). "Safepoints" is what A needs, "all" what B needs. The
state of a thread was either in a thread-local variable or passed to each function.

| Program | Today | Safepoints | All, thread-local | All, passed on |
|---|---|---|---|---|
| Creating trees | 556 | 557 (0%) | 683 (+22%) | 696 (+25%) |
| Walking a tree | 456 | 448 (-2%) | 738 (+61%) | 745 (+63%) |
| `HashMap` and sorting | 480 | 487 (+1%) | 609 (+26%) | 599 (+24%) |
| Text | 389 | 396 (+1%) | 431 (+10%) | 432 (+11%) |
| Loops over arrays | 455 | 725 (+59%) | 671 (+47%) | 661 (+45%) |

- Safepoints are only noticeable in short loops, which LLVM can no longer vectorize.
- Following the rules for data races adds 3% at most.
- The state of a thread is expensive, since it is used in almost every function. The
  prototype read one address more than necessary for some of it, so these numbers are an
  upper limit. For macOS, `clang` turns each access to a thread-local variable into a call,
  so there it should be passed on.
- Not measured: stopping threads, locks, and how much faster B is with several processors.

## Decision

1. **Programs that cannot start a thread stay as they are.** The compiler decides that by
   whether the function that starts one is part of the program. They lose no speed.
2. **Threads take turns at first (A)**, and run at the same time (B) as a later step of its
   own. All else that threads need is the same for both: the methods of `Thread`,
   `synchronized`, waiting, safepoints and a collector that knows several threads.
3. **Locks belong to the runtime**, which finds them by the address of the object. Objects
   get no additional field.
4. **Rules for memory:** programs may only rely on what Java promises. In particular,
   `volatile` is required where Java requires it, even if A would work without. The
   documentation says so, so that programs keep working with B.
5. NIR gains no new concept for A. B needs global variables that belong to a thread, which
   will be decided then.

## Consequences

- Threads work much sooner, and mistakes are much easier to find: a test can change turns at
  every safepoint, in an order that a number determines, and repeat a failure exactly. That
  is not possible with B.
- Until B exists, dividing a calculation among threads makes it slower instead of faster.
  Programs that mostly wait, such as those for input or the network, do not suffer.
- There are two kinds of compiled code to test. The tests can compile every existing program
  as if it had threads.
- A function that calls itself without any loop has no safepoint. Others wait until it ends.
- Code outside of NeonMulti that takes long would block all threads, unless the runtime gives
  up the turn first.

## Steps

| Step | Adds | Finished when |
|---|---|---|
| T1 (done) | `Thread` with `start`, `join`, `sleep`, `interrupt` and daemons; taking turns; a collector for several threads | Existing programs pass when compiled as if they had threads, also with a collection and a change of turns at every safepoint |
| T2 (done) | `synchronized`, `wait` and `notify`, `volatile`, classes that several threads initialize | Programs with known results pass with many orders of turns |
| T3 (done) | From `java.util.concurrent`: executors, futures, atomic variables, locks, `ConcurrentHashMap` | The same |
| T4 | Threads at the same time (B), after an ADR of its own | A calculation gets faster with more threads |

### Notes on T1

- The runtime copies the references of a thread elsewhere while others have their turn, so
  all share one stack for them. Nothing in compiled code changed for that.
- Loops read a variable that is set when another thread has waited for 5 milliseconds.
- For tests, `NEON_TURNS=<number>` lets that number decide all changes of turns. Time then
  passes in small steps as well, so that everything can be repeated.
- All programs of the tests also run next to another thread, with a collection at each
  allocation.

### Notes on T2

- A lock costs about 60 ns if no other thread wants it, compared with 11 ns in Java. One that
  is given up goes directly to the thread that has waited for the longest time.
- `volatile` needs nothing, as long as threads take turns: other threads only run during
  calls that the compiler does not look into.
- With a seed, programs only see the time that passes for them, and end with a message if all
  threads wait for each other. This also helps to find mistakes in programs.

### Notes on T3

- The classes are written in Java like the rest of the library, on top of the locks from T2.
- Atomic variables need no locks, because other threads only run in loops and during calls
  that wait. **T4 has to change this**, along with every other method of the library that
  relies on it. The comment at the top of `library/concurrent.java` says so.
- A task in a pool costs about 370 ns, compared with 860 ns in Java, where the threads really
  compete. `ConcurrentHashMap.merge` takes 120 ns instead of 50.

## Answers of the project owner

- Threads take turns first (A), without a speedup until T4.
- Whether T4 follows right after T3 is open.
