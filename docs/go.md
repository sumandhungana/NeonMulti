# Go

`neon run main.go` compiles Go source to a native executable and runs it. The first five
steps of the plan work, and the sixth except for `sync`. [ADR 19](adr/0019-go.md) and
[ADR 21](adr/0021-goroutines.md) have the decisions and measurements.

The reference is Go 1.27 with its specification. Programs compile without `go`, which is only
used to test.

## What works

- `package main` in one file, with `init` functions and `import` of `fmt`, `errors`, and parts of
  `time` and `runtime`.
- Functions with any number of parameters and results, which can have names, and with `...`;
  recursion.
- All integer and floating-point types, `byte`, `rune` and `bool`, with every operator and
  conversion between them.
- Constants, also with `iota` and implicit repetition. They are exact, and get a type where
  they are used, as in `var x uint8 = 1<<n + 3`.
- Strings, with `+`, comparisons, indices, slices and `len`, and conversions between them and
  numbers, `[]byte` and `[]rune`.
- Arrays and slices of all these types, also nested, with composite literals, `append`, `copy`,
  `make`, `len` and `cap`. Slices grow to the same capacities as in Go.
- Structures, also without a name, with tags and embedded fields; `==` and composite literals for
  them.
- Pointers to variables, fields, elements and structures; `new`, also with a value.
- Defined types and aliases, in the package and in functions, and methods for the former.
- Functions, methods and function literals as values. Literals share the variables of the
  functions around them, and each iteration of a loop has its own.
- Variables of the package, initialized in the order in which they depend on each other.
- `if`, `for`, also with `range` over numbers, strings, arrays and slices, `switch` with
  `fallthrough`, `break` and `continue` with labels.
- Maps with all types of keys that Go permits, `delete` and `clear`.
- Generic functions and types with constraints and sets of types. Types that a call leaves out are
  inferred from the arguments and constraints.
- Interfaces, also embedded ones, `any` and `error`; type assertions and type switches.
- `defer`, `panic` and `recover`. An uncaught panic is reported like in Go, without the lines about
  goroutines.
- `Print`, `Println`, `Printf`, `Sprint`, `Sprintln`, `Sprintf` and `Errorf` of `fmt`, with all
  verbs, flags and widths, and `errors.New`. Methods `String` and `Error` are used like in Go.
- Goroutines, on Windows, with `go`, `runtime.Gosched` and `time.Sleep`. Thousands of them take
  turns on one processor. If all wait, the program ends with Go's message.
- Channels with and without a buffer, also for one direction only, with `close`, `len`, `cap`,
  `range` and `select`.
- `time.Duration` with its constants and methods.
- Go's rules on unused variables, imports and labels, on missing `return`, and on duplicate
  cases.
- Dividing by zero, shifting by a negative count, and wrong indices, bounds and sizes end the
  program with Go's message and exit code 2.

Everything else is reported as "not supported yet" with its position. Only the first problem
is reported, and the messages are not always those of Go.

## Known differences

- The addresses that `fmt.Println` prints for pointers and functions are other ones. Two pointers
  to the same number, string or the like can show different addresses, but are equal.
- If `String` or `Error` panics for a `nil` pointer, the program ends. Go prints `<nil>`.
- Types that consist only of lists of themselves, as in `type T []T`, and structures with more
  than 1000 values are not supported. Neither are `T.Method` for methods of embedded fields and
  `(*T).Method` for methods whose receiver is no pointer.
- A constant can depend on the size of an array type that depends on this constant. Go reports
  that.

- After a panic, the lines about goroutines are missing.
- `Printf` does not support `%x` and `%b` for floating-point numbers. The methods
  `GoString` and `Format` are not used.
- `panic` cannot be given another meaning, and `error.Error` or other methods of interfaces are not
  supported as functions with the interface as an argument.
- Methods with type parameters, which Go 1.27 has, are not supported. Neither are generic aliases,
  generic types in functions, generic functions as values without their types, and `range` over
  functions.
- A map prints and behaves like in Go, but the order of `range` is less random: it starts anywhere
  and then follows the order in which entries were added.
- Go ends a program that calls functions too deeply with a message once they need 1 GB. Here,
  the stack is smaller, with 1 MB for each goroutine. The message is shorter, and only appears in
  programs that have started a goroutine. Others crash.
- Goroutines do not make calculations faster, because they share one processor. One that waits for
  input stops all others. They start in the order of the `go` statements, while Go often begins with
  the last.
- Goroutines only change where they wait and in loops of the program, not in functions that call
  themselves.
- `<-chan int(x)`, which receives from the result of a conversion, needs parentheses:
  `<-(chan int(x))`.
- Constants whose numerator or denominator has more than 4096 bits are not supported. Go
  rounds them.
- A shift count that is a constant of a floating-point type, as in `x << float64(2)`, is an
  error, as the specification says. Go's compiler accepts it.
- Go can keep a small slice that does not leave its function on the stack, and `append` then
  starts with room for 32 bytes. Here, `cap` is always what Go gives other slices.

## Plan

Each step ends with programs that print the same as with `go run`, and with a list of invalid
programs that both reject. Everything else is reported as "not supported yet".

| Step | Adds | Needs first |
|---|---|---|
| GO1 (done) | `package main`, functions, all number types, `bool`, constants with `iota`, `if`, `for`, `switch`, constant text, `fmt.Println` for these, errors for unused variables and imports | - |
| GO2 (done) | Strings, arrays, slices, `append`, `copy`, `range`, several results, package variables | - |
| GO3 (done) | Structures, pointers, methods, embedding, functions as values | GO2 |
| GO4 (done) | Interfaces, `any`, type switches, `error`, `defer`, `panic`, `recover`, `fmt.Printf` | GO3 |
| GO5 (done) | Maps, generic functions and types | GO4 |
| GO6a (done) | Goroutines, recognizing deadlocks, `time.Sleep` | GO4, [ADR 21](adr/0021-goroutines.md) |
| GO6b (done) | Channels, `select` | GO6a |
| GO6c | `sync` | GO6b |
| GO7 | The library: `strings`, `strconv`, `sort`, `slices`, `maps`, `errors`, `math`, `os`, `bufio`, `time` | GO5 |
| GO8 | Programs of several files and packages | The port for files, which exists since step L1 of [ADR 20](adr/0020-libraries-from-source.md) |

Not planned: `unsafe`, `reflect`, cgo, assembly and packages from the internet.

## Where Go differs from NIR and Java

| Go | What the frontend does |
|---|---|
| Shifting by the width or more gives 0, or -1 for negative numbers. A negative count panics | NIR takes the count modulo the width, so compare first |
| Division by zero, wrong indices and `nil` panic, which `recover` can handle | Explicit checks, as for Java |
| Constants are exact, and errors if they do not fit | The frontend calculates with large integers and fractions. Constants beyond its limits are reported |
| Each iteration of `for` has its own variables | Matters for functions that use them, so those get a new object each time |
| Package variables are initialized in the order in which they depend on each other | Sort them; circles are errors |
| Maps have a random order, but `fmt` prints them sorted | Start at a random element, so that programs do not rely on an order |
| Strings are bytes, and `range` decodes UTF-8 | Text is not shared with Java's UTF-16 strings |
| Converting a number that is too large to an integer gives any result | The result of NIR is allowed |
| An uncaught panic prints to the error output and ends with exit code 2 | So does "all goroutines are asleep - deadlock!" |

The lines that name goroutines and memory addresses after a panic will not be the same as
with `go`. Tests compare the message and the exit code.

## What the shared parts lack

Found while planning; each is fixed in the step that needs it:

- Functions for text, numbers and time in `neon-abi` are named after Java. Those that Go can
  use as they are get neutral names. Go formats floating-point numbers differently, which `go.rs` in
  `neon-runtime` does.
- The runtime recognizes that all threads of Java wait for each other only with `NEON_TURNS`.
- Several files in one program, see GO8.

What Java's frontend has in `lexer.rs`, `fold.rs` and the like stays there. Code is only
shared once both languages turn out to need the same.
