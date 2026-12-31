# 20. Programs have several files, and libraries are compiled from source

Status: Accepted
Date: 2026-12-28

All steps for Java, L1 to L4, are implemented.

## Context

NeonMulti compiles one file. Java programs of more than one file, Go packages (GO8 in
[go.md](../go.md)) and libraries of others all need more. Users ask for Maven and Gradle.

- The `Frontend` port hands over one `Source`, a path and its text. An error has a line and a
  column, but no file.
- HIR and NIR already know several files. Java's own library consists of six, which are
  compiled together with the program. Its methods are only compiled if they are used.
- The Java frontend finds classes by their simple names. Two classes with the same name in
  different packages are not possible. Imports from outside of `java` are rejected.
- [ADR 7](0007-java-from-source.md) decided to compile Java from source, not bytecode. It named
  the price: libraries that exist only as `.jar` files cannot be used.
- Maven and Gradle need a JDK. NeonMulti must not.

### Measurements

The sources of six libraries from Maven Central, each file on its own, with today's frontend.
Imports from outside of `java` were removed first.

| Library | Files | Lines | Parsed | Files with reflection | Needs other libraries |
|---|---|---|---|---|---|
| minimal-json 0.9.5 | 15 | 3,964 | 15 | 0 | no |
| json (org.json) 20240303 | 25 | 10,077 | 20 | 2 | no |
| commons-csv 1.12.0 | 11 | 5,824 | 10 | 0 | commons-io, commons-codec |
| commons-text 1.12.0 | 99 | 28,802 | 92 | 0 | commons-lang3 |
| slf4j-api 2.0.16 | 47 | 7,096 | 44 | 3 | no |
| gson 2.11.0 | 78 | 18,408 | 52 | 28 | annotations only |

- All six publish their sources.
- 233 of 275 files (85%) can be parsed. Most of the others fail because of annotations.
- After that, most files stop at a class of another file, or of the JDK, such as `Writer`,
  `CharSequence`, `Serializable` and `BigDecimal`.
- All of minimal-json in one file stops only at gaps in our library: `Serializable`, `Writer`,
  `StringWriter`, `ObjectInputStream`, `ClassNotFoundException`, `Float.parseFloat`, and
  methods for parts of a `char[]` in `Reader`, `StringBuilder` and `String`. The experiment
  ended there, so there can be more.

## Decision

1. **A program is a set of files.** The compiler gets a new port through which a frontend reads
   files and lists folders. `neon-cli` implements it, so the compiler still reads no files
   itself. Errors name their file.
2. **Frontends ask for the files that they need,** following the rules of their language:
   - Java: a class `a.b.C` is in `a/b/C.java`, below the folder that the package of the first
     file implies. That is how `java Main.java` works since Java 22.
   - Go: `neon run main.go` compiles that file, and `neon run .` the package in the folder, as
     with `go run`. Other packages are found through `go.mod`.
3. **Classes are known by their full names,** and Java's rules on access between packages apply.
4. **Libraries are compiled from source,** which confirms ADR 7. They are in the folder `libs`
   next to the program, or `vendor` for Go. Files that end in `-sources.jar` can be used as
   they are.
5. **Only what a program uses of a library has to be supported.** Unsupported code elsewhere in
   it is no error. If it is used, the message names the place in the library and the call that
   leads there.
6. **`neon fetch` downloads libraries,** as a command of its own. It reads the dependencies in a
   `pom.xml`, including those of the libraries, and writes sources to `libs` and their
   checksums to a file that belongs into version control. `run` and `build` never use the
   network, and no code from a library runs during compilation.
7. **Maven's plugins and Gradle's build files are not supported.** ([ADR 22](0022-java-projects.md)
   now reads what Gradle's files usually say, without running them.) Both are programs that need a
   JVM. Projects that use Gradle can list their dependencies in a small `pom.xml`, since their
   libraries come from the same repositories.
8. **Reflection stays unsupported.** Annotations are read and ignored, unless they have a
   meaning for the compiler.

## Consequences

- Java projects with several files work, and Go needs only its own rules on top (GO8).
- Small libraries without reflection become possible. Spring, Hibernate and Jackson do not, and
  gson probably not either. Neither do libraries that are written in Kotlin or Scala, or that
  publish no sources or generate them during their build.
- Most of the work moves to our Java library. Each library that is added shows what is missing.
- Finding classes by full names changes a central part of the Java frontend.
- Larger programs take longer to compile. Unused files are not even read, but there is no
  separate compilation. That has to be measured with the first library.
- Archives need decompression, and downloads need TLS. Windows 10 and macOS come with `curl`,
  so only the first may need a dependency, which is decided in its step.
- An executable contains the code of its libraries, so their licenses apply to whoever passes
  it on. `neon fetch` shows the licenses that the `pom.xml` of each library names.
- Checksums notice that a library changed, not that it was harmful from the beginning.

## Alternatives

- **Bytecode:** works without sources, and for Kotlin and Scala. But it needs a second frontend
  that turns stack code into HIR, and bytecode of today relies on `invokedynamic`. Reflection
  and the missing parts of the JDK would remain, which are the larger obstacles. A frontend for
  `.class` files can still be added later as an adapter of its own.
- **Plugins for Maven and Gradle that call `neon`:** familiar to users, but they need a JDK. They
  can be added later, on top of the same commands.
- **The command line reads all files of a folder first:** a simpler port, but it reads and parses
  whole libraries for a few classes, and it would have to know the rules of each language.
- **A project file of our own:** another format to learn, without a need so far.

## Steps

| Step | Adds | Finished when |
|---|---|---|
| L1 (done) | The port for files, errors with file names, Java packages, full class names, access between packages | A Java program of several packages prints the same as with `java`, and invalid access is rejected |
| L2 (done) | `libs` with folders of sources, annotations, unsupported code that is not used, the missing parts of our library | A program uses an unchanged minimal-json, with the output of `java` |
| L3 (done) | `-sources.jar` files; org.json as the second library | The same for org.json |
| L4 (done) | `neon fetch` with `pom.xml`, checksums and licenses | A new folder with only a `pom.xml` and a program runs after `neon fetch` |
| GO8 | Go packages and `vendor` | As planned in go.md, after GO7 |

### Notes on L1

- The port is `Files` in `neon-compiler`. A frontend lists folders before it reads a file, since
  not all systems tell upper case from lower case when they open one.
- Which files are needed is decided from the names in the source, before any of them has a
  meaning. That can read a file too many, whose mistakes are then reported, but never one too few.
- A class in the same folder now hides one that `import java.util.*` provides, as in Java 22 and
  with `javac`. Programs in a folder with an unrelated `Arrays.java` notice that.
- `javac` 21 agrees with 61 of the 65 cases in `tests/packages.rs`. The others are three features
  that are reported as not supported, and a file outside of its folder, where the rules of
  `java Main.java` differ from those of `javac`.
- Compiling the largest test programs takes about 3% longer.

### Notes on L2

- What is not supported in a library is tolerated on three levels. A method or constructor whose
  body cannot be parsed or compiled matters once something calls it. A member whose declaration
  has an unknown type matters once it is used. A class with an unknown supertype, or in a file
  that cannot be parsed at all, matters once code names it.
- The rules of the language are only checked in library code that is used, since its authors
  compiled it already.
- Every request to compile a function remembers the call that led to it. That is how messages
  find the line in the program.
- minimal-json needed nothing new in the language, but `Reader` and `Writer` with all their
  methods, `ClassNotFoundException`, `Serializable`, `Float.parseFloat`, `String.getChars` and
  three methods for parts of a `char[]`.
- org.json stops at `Reader.markSupported`, which is the first of the gaps for L3.

### Notes on L3

- `neon-cli` reads archives with about 300 lines of its own, so there is no new dependency. The
  frontend does not notice them: to the port `Files`, an archive is a folder.
- Archives are not trusted. Damaged ones are errors, and files above 64 MB are not read.
- L2 rejected a program if anything it could reach in a library was not supported. org.json's
  `put` can reach reflection for objects of unknown classes, so no program could have used it.
  Now an unsupported statement in a library becomes one that throws an `Error` with its place.
  Nothing is approximated, but some problems only show when the program runs. `--trace` lists
  them. If a method can do nothing else and the program itself calls it, that remains an error
  during compilation.
- A library that catches `Throwable` also catches this `Error`.
- org.json needed `BigInteger` and `BigDecimal`, marks in readers, `Appendable`, `URLEncoder`,
  `URLDecoder`, `Locale`, `java.lang.reflect.Array` and a few methods. In the language, only
  the type that a call of `super.method()` is expected to have was missing.
- Java 21 agrees with all of about 61,000 results of random calculations with large numbers.

### Notes on L4

- `neon fetch` is a part of `neon-cli`, in the folder `fetch`. The compiler does not know it. It
  starts `curl`, and only accepts `https`. XML and SHA-256 are about 300 lines of our own, so
  there is still no dependency.
- Like Maven, it follows parents, properties, `dependencyManagement` with imports, scopes,
  optional libraries and exclusions, and the shortest way decides on a version. Profiles, ranges
  of versions, snapshots, classifiers and other repositories are not supported. All but profiles
  and repositories are reported.
- Libraries of the scope `provided` count if the project itself names them.
- `neon.lock` has the checksums and belongs into version control. A download with another one is
  an error. The first download of a library is trusted, since only the connection is checked.
- Files that `neon fetch` did not write, or that somebody changed, are never overwritten or
  removed.
- A library without sources is an error if the project names it, and a note if another library
  does. Many of those are empty or contain only annotations.
- In projects with the folder `src/main/java`, `libs` is next to `src`.
- Fetching commons-text with commons-csv, gson with slf4j, guava, and jackson-databind works, but
  the lists of libraries were not compared with those of Maven, which was not at hand.

## Answers of the project owner

- L1 comes before GO3.
- Large frameworks such as Spring stay out of reach.
