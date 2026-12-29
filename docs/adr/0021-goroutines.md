# 21. Goroutines are fibers with stacks of a fixed size

Status: Accepted
Date: 2026-12-29

## Context

[ADR 19](0019-go.md) decided that goroutines are fibers: stacks that the program changes itself,
which take turns on one thread of the operating system. It left the details open, and asked to
test first whether the garbage collector and Rust's standard library get along with them.

Threads of Java ([ADR 18](0018-threads.md)) do not suit Go. Programs start thousands of goroutines,
and 10,000 threads failed.

### Tests

A prototype outside of the project ran on Windows x64, with the collector of the project. It is not
part of the repository.

| Question | Result |
|---|---|
| Does the collector find all references? | Yes. 200 fibers built lists with a collection at every allocation, and all lists were intact, also with the check that overwrites unreachable objects |
| Why does it? | It never looks at native stacks. References are on a stack of their own (ADR 17), which a thread already gives away when its turn ends |
| Does Rust's standard library work in fibers? | Yes: formatting, files, thread-local variables, starting threads, and panics that are caught, with changes in between |
| Is endless recursion noticed? | Yes. The program ends with a message, and nothing else is overwritten |

| Fibers | Reserved for each | Created and waiting | Until all have ended | Memory used by each |
|---|---|---|---|---|
| 10,000 | 256 KB | 62 ms | 112 ms | 18 KB |
| 10,000 | 64 MB | 81 ms | 320 ms | 22 KB |
| 100,000 | 256 KB | 0.6 s | 1.1 s | 18 KB |
| 100,000 | 1 MB | 1.4 s | 2.6 s | 20 KB |
| 100,000 | 64 MB | 13 s | 18 s | 22 KB |

Reserved memory costs only addresses. What a stack has used once stays in use until it is freed.

| Going to another stack and back | Time |
|---|---|
| Fibers of Windows, with a queue of those that are ready | 230 to 370 ns |
| Assembly of our own, without a queue | 45 ns |
| Giving 5 references away and taking them back, as for Java's threads | 120 to 200 ns |
| For comparison: a number through a channel in Go 1.27 on one processor, all included | 390 to 440 ns |

macOS was not tested. It has no such functions that are not deprecated.

## Decision

1. **Windows' own fibers on Windows, a few lines of assembly elsewhere.** Both are in
   `neon-platform`, behind the same functions: create a stack, change to it, free it. The fibers of
   Windows are slower, but documented, and Windows itself makes their stacks grow and guards their
   ends. Rust supports functions in assembly since 1.88, our minimum version.
2. **Each goroutine reserves 1 MB.** The stack of `main` stays as it is. Stacks of goroutines that
   have ended are used again.
3. **Goroutines change where they wait, and in loops** if others are ready and 10 ms have passed. The
   safepoints that loops have for Java's threads serve for this. As with these, programs that never
   use `go` have none and stay as fast as they are.
4. **They have a scheduler of their own** in `neon-scheduler`, next to the one for threads. Its
   record of a goroutine keeps the references while others run, instead of a map that all share.
   What belongs to a goroutine besides that is the current panic.
5. **Channels, `select` and `sync` are written in Go,** in our library, on top of two functions of the
   runtime: wait, and let another goroutine continue. They need no atomic operations, because
   goroutines only change at known places.
6. **If no goroutine can continue** and none sleeps, the program ends like in Go, with "all goroutines
   are asleep - deadlock!" and exit code 2. When `main` returns, the others are cut off.
7. **`NEON_TURNS=<number>` decides the order,** as for Java, so that tests can try many orders and
   repeat each. Without it, `select` chooses at random among the cases that are ready.

## Consequences

- A program with goroutines runs on one processor. Those that wait a lot lose nothing. Those that
  divide calculations among goroutines do not get faster, as with Java's threads until step T4.
- 10,000 goroutines take about 200 MB, while Go needs 2 KB for each at first.
- A goroutine that recurses through more than 1 MB ends the program. Go allows 1 GB. `main` has more
  room, but also less than in Go.
- Handing a value over should take about as long as in Go. That has to be measured with the real
  scheduler, since the prototype had no channels.
- A goroutine that reads input or a file stops all others until it is done.
- A loop that contains no call can also be interrupted, as in Go. Endless recursion without a loop
  cannot.
- Goroutines at the same time on several processors would need what step T4 needs for Java, and
  atomic operations in the library.
- macOS needs a test of its own before goroutines are said to work there.

## Alternatives

- **Assembly of our own on Windows as well:** about 250 ns faster for each way there and back. But it
  has to change fields of the thread that Windows does not document, and create stacks that grow
  by itself. It can replace the fibers later without any other change, if programs need it.
- **Larger stacks:** 64 MB would suit almost every recursion, but takes 13 s for 100,000 goroutines.
- **Smaller stacks:** with 256 KB, twice as many start in the same time, but recursion that works
  elsewhere would fail sooner.
- **Turning functions into state machines,** as compilers do for `async`: no stacks at all, but every
  function that can wait gets other code, also through interfaces and function values.

## Steps

| Step | Adds | Finished when |
|---|---|---|
| GO6a (done) | Stacks in `neon-platform`, the scheduler, `go`, `runtime.Gosched`, `time.Sleep`, deadlocks | Programs with 10,000 goroutines work, also with a collection at every allocation and many orders |
| GO6b (done) | Channels with and without a buffer, `close`, `range`, `select` | They print the same as with Go, and end in the same way when they are misused |
| GO6c | `sync`: `Mutex`, `RWMutex`, `WaitGroup`, `Once` | The same |

`runtime.Gosched` and `time.Sleep` are part of GO6 because goroutines are hard to use without them.
The rest of these packages stays in GO7.

### Notes on GO6a

- Changing turns takes as long as in Go on one processor, about 170 ns. Starting 100,000 goroutines
  that sleep takes 1.4 s instead of 0.5 s, and a million short ones, whose stacks are used again, the
  same as in Go. Two that only calculate in short loops take twice as long, as the pauses keep LLVM
  from using vectors.
- Loops in functions of the library do not let others continue, which HIR marks with
  `is_uninterrupted`. A test had found that a goroutine could change a map while another one made
  it larger. Channels rely on this as well.
- Nothing but references is exchanged when the turn changes. The variable for the current panic is
  always empty by then.
- Compiled programs do not run what Rust does at the start of a program, so there was no message for
  a full stack, unlike in the prototype. `neon-platform` now handles that itself for programs that
  start a goroutine.
- On systems other than Windows, the first `go` ends the program with a message. The assembly for
  macOS needs a machine to test it on.

### Notes on GO6b

- Channels are a generic type of the library, in `library/channel.go`, like maps. Each has a queue
  of those that wait to send and one of those that wait to receive. A value goes directly to
  whoever waits.
- A `select` counts the cases that can run and picks one at random. If there is none, the goroutine
  waits in the queues of all channels at once, and leaves the others when it continues.
- Compared to Go on one processor: a million values there and back between two goroutines take 0.42 s
  instead of 0.5 s, twenty million through a buffer of 128 0.5 s instead of 1.0 s, and three million
  through a `select` 0.7 s instead of 1.2 s.
- With a seed, the numbers that decide about `select` and about the start of `range` over maps are
  the same each time as well.
