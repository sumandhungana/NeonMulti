# Java support

`neon run Main.java` compiles Java source to a native executable and runs it. No
JDK is involved at any point.

```text
.java -> tokens -> AST -> HIR -> NIR -> LLVM IR -> clang + neon-runtime -> executable
```

To install and use it, see [getting-started.md](getting-started.md).

## What works

- Projects in the layout of Maven and Gradle, with `neon run` in their folder; see
  [below](#projects). Code written for Java 8, 11, 17 or 21 is treated alike.
- `sealed` classes and interfaces; patterns in `switch` and `instanceof`, with records within
  records, `when`, `case null` and `var`; `_` for variables that are not needed.
- `assert`, which is only checked by the compiler, since `java` ignores it without `-ea`.
- `CharSequence`, also with classes of one's own, and `StringBuffer`.
- `Vector`, `Hashtable`, `Enumeration` and `Properties`, with the same order as in Java; `EnumMap`
  and `EnumSet`.
- `getFirst`, `removeLast`, `reversed` and the like of lists, deques, and ordered sets and maps;
  `subMap`, `headSet`, `descendingMap` and the other views of `TreeMap` and `TreeSet`.
- `UUID`, `SecureRandom`, with numbers from the operating system, and `Base64`; `getBytes` and
  `new String` of bytes, with `Charset` for UTF-8, UTF-16, ASCII and ISO 8859-1.
- `Thread.ofVirtual`, `startVirtualThread` and `newVirtualThreadPerTaskExecutor`.
- Libraries in source form, in the folder `libs` next to the program; see
  [below](#using-libraries).
- Annotations, which have no effect besides `@Override`, and `@interface`.
- `Reader`, `Writer`, `StringReader`, `StringWriter` and classes of one's own that extend them.
- Programs of several files and packages. A class `a.b.C` is in `a/b/C.java`, below the folder
  that the package of the first file implies, as with `java Main.java` since Java 22. Only files
  whose classes are mentioned are read. Imports of single classes, of packages and of nested
  classes; `public`, `protected`, `private` and access within a package, with Java's rules.
- Classes with fields, constructors, methods, `this` and blocks that initialize objects; any
  number of classes per file; overloading and recursion.
- `static` nested classes; inner classes, with `outer.new Inner()` and `Outer.this`; classes,
  records, enums and interfaces within methods.
- Inheritance, abstract classes, interfaces with `default`, `static` and `private`
  methods, `super`, `@Override` and Java's rules for overriding.
- Enums with fields, constructors, methods and bodies for constants; `values`, `valueOf`,
  `name`, `ordinal` and `compareTo`; `switch` on them, without `default` in an expression
  that lists all constants.
- Records, with all constructors and methods that Java adds, and compact constructors.
- Methods and constructors with a variable number of arguments, as in `int... numbers`.
- `throw`, `try`, `catch` with alternatives, `finally`, exception classes of one's own, and
  Java's rules on checked exceptions. The checks of the language, such as those for `null`
  and indices, throw exceptions that can be caught.
- `Throwable` with `getMessage`, `getLocalizedMessage`, `getCause`, `initCause`, `toString`
  and `printStackTrace`; the common exceptions of `java.lang`, and `IOException`,
  `UncheckedIOException`, `FileNotFoundException`, `NoSuchElementException`,
  `InputMismatchException`, `ConcurrentModificationException` and `EmptyStackException`.
- Generic classes, interfaces, records and methods, with bounds, wildcards, raw types, `<>`
  and inferred type arguments; `Comparable`.
- `String.format`, `printf` and `formatted`; `split`, `matches`, `replaceAll`, `Pattern` and
  `Matcher`; text blocks.
- Input with `Scanner`, or `BufferedReader` and `InputStreamReader`, from `System.in` or
  text; `System.err`, `System.exit`, `currentTimeMillis` and `nanoTime`.
- `try` with resources, and suppressed exceptions.
- `Random` with the same sequences as in Java, `Math.random` and `Collections.shuffle`.
- Collections: `List`, `ArrayList`, `LinkedList`, `Stack`, `Queue`, `Deque`, `ArrayDeque`,
  `PriorityQueue`, `Map`, `HashMap`, `LinkedHashMap`, `TreeMap`, `Set`, `HashSet`,
  `LinkedHashSet`, `TreeSet`, `Iterator`, `ListIterator`, `Optional`, `Collections`,
  `Arrays`, `List.of` and the like, and `for` over anything `Iterable`. Hash tables have
  the same order as in Java.
- Streams: `Stream`, `IntStream`, `LongStream` and `DoubleStream` with the operations of
  Java 17 except `mapMulti`, `spliterator` and the builders of numbers, and all
  `Collectors` except the concurrent ones. They only do
  what is needed, in the same order as in Java, and those of numbers create no objects for
  them.
- Threads: `Thread` with `start`, `join`, `sleep`, `interrupt`, daemons, states and handlers for
  exceptions that nothing catches; `synchronized`, `volatile`, `wait`, `notify` and
  `notifyAll`. They take turns, so they do not make a calculation
  faster; see [ADR 18](adr/0018-threads.md).
- `import static`, and type variables in `throws`.
- From `java.util.concurrent`: executors, also for later and repeated tasks, `Future`,
  `CompletableFuture`, `ForkJoinPool` with `RecursiveTask`; atomic variables; `ReentrantLock`
  with conditions and `ReentrantReadWriteLock`; `CountDownLatch`, `CyclicBarrier` and
  `Semaphore`; `ConcurrentHashMap`, blocking queues, `ConcurrentLinkedQueue` and
  `CopyOnWriteArrayList`. Also `ThreadLocal` and `Collections.synchronizedList` and the like.
- `Name.class` and `getClass`, for comparisons and names.
- `System.arraycopy`, `clone` of arrays, `String.join` and `StringJoiner`.
- Lambda expressions, method references and anonymous classes, which can use the variables
  and the object around them; the functional interfaces of `java.util.function`,
  `Runnable`, `Callable`, and `Comparator` with `comparing`, `thenComparing`, `reversed` and
  the like.
- Automatic conversion between primitive types and their classes, as in `Object o = 1`,
  with the same shared objects for small numbers as in Java; the values, comparisons and
  hash codes of `Integer`, `Double` and the others, and `Number`.
- `Object` with `equals`, `hashCode` and `toString`; the null-safe methods of `Objects`,
  and `Objects.hash`.
- `instanceof`, also with a variable as in `o instanceof String s`, and casts.
- `StringBuilder`.
- Static fields and `static` blocks, with initial values and the order in which Java
  initializes classes.
- `String`: literals, `+` and `+=`, `==`, `switch`, and the methods `length`, `charAt`,
  `isEmpty`, `isBlank`, `equals`, `equalsIgnoreCase`, `compareTo`, `hashCode`, `indexOf`,
  `lastIndexOf`, `contains`, `startsWith`, `endsWith`, `substring`, `trim`, `strip`,
  `replace`, `repeat`, `concat`, `toUpperCase`, `toLowerCase`, `toCharArray` and
  `String.valueOf`; `new String` of a string or `char[]`.
- Arrays of primitive types, strings and objects, with up to 8 dimensions: `new`, `{...}`,
  `length`, `for` over their elements, and their use as arrays of a superclass.
- Program arguments: `neon run Main.java first second`.
- All eight primitive types, `var` and `final`, every operator on them, implicit
  and explicit conversions, constant expressions.
- `if`, `while`, `do`, `for`, `break` and `continue` with labels, `return`.
- `switch` as a statement and as an expression, with `:` and `->`, on `int`, `short`,
  `byte`, `char`, `String` and enums.
- From `Math`: `abs`, `max`, `min`, `signum`, `floor`, `ceil`, `rint`, `round`, `sqrt`,
  `cbrt`, `pow`, `exp`, `log`, `log10`, the trigonometric functions, `floorDiv`,
  `floorMod`, `toRadians`, `toDegrees`, `PI` and `E`.
- `MIN_VALUE`, `MAX_VALUE`, `SIZE` and `BYTES` of the wrapper classes; `max`, `min` and
  `sum` of `Integer` and `Long`; the special values and checks of `Float` and `Double`;
  `parseInt`, `parseLong`, `parseDouble`, `parseBoolean`, `toString`, `toBinaryString`,
  `toOctalString` and `toHexString`; `isDigit`, `isWhitespace`, `toUpperCase` and
  `toLowerCase` of `Character`.
- `System.out.print` and `println` of primitive values, strings and `char[]`.
- Java's rules on types, reachability and assignment before use.
- Exceptions that nothing catches end the program with a stack trace and exit code 1.

Everything else is reported as "not supported yet" with its position.

### Projects

`neon run`, `neon build` and `neon emit` accept a folder, a `pom.xml`, a `build.gradle` or a
`build.gradle.kts` instead of a source file. Without any, they use the current folder.

- Sources are in `src/main/java`. Without a build file, they can be in `src` or the folder itself.
- The program starts with the main class that the build file names: `mainClass` of a plugin or the
  property `exec.mainClass` for Maven, and `mainClass`, `mainClassName` or `Main-Class` for
  Gradle. Otherwise, it is the only class with a `main` method.
- Build files are read, not run. Of those for Gradle, `neon` understands libraries written as
  text, as `group: ..., name: ..., version: ...` and with `platform`; `exclude` and
  `transitive = false`; and variables with a fixed text, also from `gradle.properties`. Anything
  else in `dependencies` is an error with its line. As with Gradle, the newest version of a
  library wins.
- Projects of several modules, version catalogs (`libs.versions.toml`), generated code, and
  files in `src/main/resources` are missing.

### Using libraries

`neon fetch` downloads the libraries that a `pom.xml` or a build file of Gradle names, and those that they need, from Maven
Central. It needs no Maven or JDK, only `curl`, which Windows and macOS come with:

```xml
<project>
  <dependencies>
    <dependency>
      <groupId>org.json</groupId>
      <artifactId>json</artifactId>
      <version>20240303</version>
    </dependency>
  </dependencies>
</project>
```

```text
> neon fetch
org.json:json:20240303 (Public Domain)
1 library in `libs`: 1 downloaded, 0 already there, 0 removed
> neon run Main.java
```

It also writes `neon.lock` with the checksums of the libraries. Keep that file in version control,
so that everybody gets the same ones. `NEON_REPOSITORY` names another repository, by its address or as a folder.

Libraries can also be added by hand.

Each library is an archive or a folder in `libs`, next to the folders of the program's packages,
or next to `src` if those are in `src/main/java`. It contains the source files of the library in the folders of their packages. Many libraries on
Maven Central have them in the archive whose name ends with `-sources.jar`, which can be used as
it is:

```text
Main.java
libs/minimal-json/com/eclipsesource/json/Json.java
libs/minimal-json/com/eclipsesource/json/JsonArray.java
...
libs/json-20240303-sources.jar
```

`Main.java` can then `import com.eclipsesource.json.Json`. Only what the program uses has to be
supported. Where that is not the case, the message names the place in the library and the line
of the program that needs it:

```text
error: libs/x/x/L.java:9:19: not supported yet: the class `Phaser` (needed by M.java:2)
```

[minimal-json](https://github.com/ralfstx/minimal-json) 0.9.5 works in all the ways that
`tests/projects/json` uses it, and [org.json](https://github.com/stleary/JSON-java) 20240303 in
those of `tests/projects/orgjson`.

A method of a library can contain something unsupported that the program never gets to. So it
only matters when it runs: the program then throws an `Error` that names the place in the
library. `neon run --trace` lists all such places. In org.json, these are the conversion of
arbitrary objects, which needs reflection. A method that could do nothing else is still an error
when the program calls it.

Libraries that need reflection do not work. The license of
a library applies to executables that contain it.

### Programs in archives

`neon run app.jar` compiles the classes in an archive that names its `Main-Class`, without any source
code. No JDK is needed for that, only to create the archive. Class files up to Java 21 can be read.

These are the first two steps (B1 and B2) of [ADR 23](adr/0023-java-bytecode.md). They cover classes of
all kinds, objects, arrays, exceptions, `synchronized` and threads. **Lambda expressions, method
references, patterns in `switch`, and the methods that records get without declaring them are not
supported yet.** Neither is text joined with `+`, unless the classes were compiled for Java 8, or
with the option `-XDstringConcat=inline` of `javac`.

Something unsupported in what the main class runs is an error, with the class and line. In other
classes, it throws an `Error` when it runs, as in libraries.

### Finding mistakes with threads

With the environment variable `NEON_TURNS` set to a number, that number decides when threads
take turns. The same one always leads to the same order, so a mistake that happens once
happens every time:

```sh
neon build Main.java
for seed in 1 2 3 4 5; do NEON_TURNS=$seed ./Main; done
```

The program also ends with a message if all threads wait for each other.

## Known differences

- An `OutOfMemoryError` can only be caught for arrays with more than about a million
  elements. Otherwise the program ends with `out of memory`. There is no limit unless the
  environment variable `NEON_MAX_HEAP_MB` sets one, while Java has one by default. See
  [ADR 17](adr/0017-garbage-collection.md) for the garbage collector.
- A `NullPointerException` does not say what was `null`, and a `ClassCastException` does
  not name the modules of the classes.
- Formatting always follows the conventions of the English language. Dates (`%t`) and
  hexadecimal floating-point numbers (`%a`) are missing.
- Regular expressions report looking behind, possessive groups, Unicode categories and a
  few rare escapes as not supported when the program runs. A group that matches nothing
  within a repetition, as in `(\b)*`, can be reported differently than in Java.
- `Character.isLetter` counts a few more characters outside of ASCII than Java does.
- `mapMulti` of streams is missing.
- `parallel` streams run like others. A collection that changes while a stream reads it is
  noticed at the next element, which can be earlier than in Java.
- Streams have the type of an abstract class instead of an interface.
- A name that `import static` takes from several classes is not supported.
- `Map.of` and `Set.of` have the order in which the elements are given. Java's order
  differs between runs.
- A `HashMap` with very many colliding keys can have another order than in Java, which
  then uses trees.
- Programs with many collections or streams take two to five seconds to compile.
- Anonymous classes with `<>` only work as the initial value of a variable or field of the same
  class with exact type arguments. Those after `outer.new`, and `outer.super(...)`, are missing.
  A class within a method cannot hide another one there that has the same name.
- Each evaluation of a lambda expression creates an object, also where Java reuses one.
- Generic constructors, and types such as `A<B>.C.D`, are missing. A few calls need explicit type arguments that Java can infer.
- An object of a wrong class in a generic one, which takes an unchecked conversion, can be
  noticed when it is read as an `Object`, where Java does not mind.
- An `Object` cannot be compared to a number with `==` without a cast.
- Text joined from constant floating-point numbers, as in `"v" + 1.5`, is not a constant
  expression. It cannot be a `case` label, and `==` can differ.
- `toUpperCase` and `toLowerCase` know a newer version of Unicode than Java 21 does. This
  affects 24 rare characters.
- `Double.parseDouble` does not accept hexadecimal numbers.
- `Enum` and `Record` can be used as types, but not `Comparable`.
- Output is always UTF-8. Java may use another encoding on Windows.
- Stack traces leave out the methods of the Java library. A `NoClassDefFoundError` for a
  class that could not be initialized does not name the cause.
- `getStackTrace` is missing, and assertions cannot be enabled.
- An exception from the method that returns a component of a record is not wrapped in a
  `MatchException` when a pattern calls it.
- Trigonometric functions, `exp`, `log`, `cbrt` and `pow` can differ in the last digit,
  which Java permits.
- Constructors that call each other in a circle with `this(...)` are not rejected.
- Endless recursion crashes instead of throwing `StackOverflowError`.
- Of `java.util.concurrent`, `Phaser`, `Exchanger`, `StampedLock`, `ConcurrentSkipListMap`,
  `LinkedBlockingDeque`, `Flow` and the more unusual methods are missing. A thread that waits
  for a `ReentrantReadWriteLock` to write can wait for as long as others keep reading.
- Of `Class`, there are only the methods for names and kinds, and `getClass` does not work for
  arrays.
- A thread only lets others run in loops, and when it waits. Programs should not rely on
  that, since it will change: they need everything that Java requires for shared data.
- Final variables cannot be assigned in loops, so a few valid programs are rejected.
- Whether the library has an imported class is only checked when the program uses it, and its
  classes can be used without an import.
- A method with the same name and parameters as one that is only visible in another package,
  in a subclass, is not supported. In Java, both exist side by side.
- `javac` rejects some mistakes in libraries and annotations that are not reported here, such as
  a missing value of an annotation.
- `Object.clone` can be overridden, but not called with `super.clone()`.
- `BigDecimal` has no `MathContext`, and `BigInteger` no operations on bits such as `and`.
- `URLEncoder` and `URLDecoder` only know UTF-8, and `Locale` only `ROOT`, `ENGLISH` and `US`.
- A mark in a `BufferedReader` stays valid, however much is read after it.
- Virtual threads are threads of the operating system, so a program can have hundreds, but not
  hundreds of thousands of them. Their `toString` does not name the thread that runs them.
- `Properties` can only be read from a `Reader`, and `store` is missing. `UUID.nameUUIDFromBytes`,
  the class `Dictionary`, and all other encodings are missing as well.
- `Hashtable` and `Vector` extend `AbstractMap` and `AbstractList` like their successors.

## Plan

| Step | Adds | Needs first |
|---|---|---|
| J1 (done) | Static methods, primitive types, control flow, printing | - |
| J2 (done) | `switch`, static fields, `Math`, `Integer.MAX_VALUE` and the like | Global variables in NIR |
| J3 (done) | `String` values, arrays, `for` over arrays, program arguments | A managed heap in the runtime; arrays in the LLVM backend |
| J4a (done) | Classes: fields, constructors, methods, static nested classes; `StringBuilder` | Objects in the LLVM backend |
| J4b (done) | Inheritance, interfaces, abstract classes, `Object`, `instanceof` | Subtyping and type information in NIR |
| J4c (done) | Enums, records, `static` blocks, varargs | - |
| J5 (done) | `throw`, `try`, `catch`, stack traces | Exceptions in HIR |
| J6a (done) | Numbers and other primitive values as objects | J4 |
| J6b (done) | Generic classes and methods | J6a |
| J6c (done) | Lambdas, method references, anonymous classes | J6b |
| J6d (done) | Core collections, and `for` over them | J5 and J6b |
| J7a (done) | Formatting, regular expressions, input, resources, random numbers | J6 |
| J7b (done) | Inner classes without `static`, local classes, initializer blocks | J6c |
| J7c (done) | Streams, `import static` | J6 |
| J8a (done) | Projects by their folder, build files of Gradle | L4 |
| J8b (done) | The language of Java 21: sealed classes, patterns, `assert` | J5 |
| J8c (done) | The classes that old and new programs use most: `CharSequence`, `StringBuffer`, `Vector`, `Hashtable`, `EnumMap`, `Properties`, `UUID`, `Base64`, `getBytes`, `getFirst`, `reversed`, `subMap`, virtual threads | - |
| J8d | Files: `File`, `FileReader`, `FileWriter`, `Files`, `Path`, resources of a project | The platform layer of the runtime |
| J8e | Dates and times: `java.time`, `Date`, `SimpleDateFormat`; `java.util.logging`, which prints them | J8c |
| J8f | Databases: `java.sql` | J8d, and a decision on drivers |
| J8g | Sockets and a small HTTP server | J8d |
| J8h | Projects of several modules, version catalogs | J8a |
| B1 (done) | Programs in archives with compiled classes: static methods, numbers, strings, branches and loops | L3 |
| B2 (done) | Objects, arrays, exceptions, locks | B1 |
| B3 to B5 | Lambda expressions and joined text, libraries without sources, large archives | See [ADR 23](adr/0023-java-bytecode.md) |

[ADR 22](adr/0022-java-projects.md) explains J8. Programs of several files and libraries have their steps in
[ADR 20](adr/0020-libraries-from-source.md), all of which are done for Java. The garbage
collector has its own steps in [ADR 17](adr/0017-garbage-collection.md), and
threads have theirs in [ADR 18](adr/0018-threads.md).

## Testing

The expected output of the programs in `crates/adapters/cli/neon-cli/tests/programs` was
printed by `java` itself (OpenJDK 21). To add a program:

```sh
java -Dstdout.encoding=UTF-8 Name.java > Name.out
```

A program of several packages is in `tests/projects`. The cases in the frontend's
`tests/packages.rs` were compared with what `javac` accepts and rejects.

Programs in `tests/failures` end with an exception. Their `.err` files contain the stack
traces of `java` for classes compiled with `javac`, since running the source directly adds
more calls.

`java` is a reference for tests only. See the `check-workspace` skill for how to
run them.
