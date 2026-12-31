# NeonMulti

A native compiler and runtime for multiple programming languages, written in Rust.
Programs become native executables that need no JVM or other language runtime.

On Windows, extract the package and double-click `install.cmd`; nothing else has to be
installed. See [getting started](docs/getting-started.md).

```sh
neon run examples/Main.java           # compile and run
neon run examples/main.go             # the same for Go
neon run --trace examples/Main.java   # also show the language and each stage
neon languages                        # list the languages
```

| Language | State |
|---|---|
| Java | A growing subset: classes, interfaces, enums, records, generics and lambdas, collections, exceptions, input, strings and formatting, arrays, primitive types, control flow, `Math`, `StringBuilder`, programs of several packages, projects for Maven and Gradle, libraries in source form, also from their `-sources.jar` |
| Go | The first five steps, goroutines and channels: functions, also as values, numbers, `bool`, strings, arrays, slices, maps, structures, pointers, methods, interfaces, generic code, errors, `defer`, `panic` and `recover`, constants, control flow, printing with `fmt` |
| Rust, Python, JavaScript | Planned |

## Documentation

| To | Read |
|---|---|
| Install and run it | [docs/getting-started.md](docs/getting-started.md) |
| See what Java code works | [docs/java.md](docs/java.md) |
| See what Go code works | [docs/go.md](docs/go.md) |
| Find your way around the code | [docs/architecture.md](docs/architecture.md) |
| Add a language | [docs/adding-a-language.md](docs/adding-a-language.md) |
| Learn the intermediate representation | [docs/nir.md](docs/nir.md) |
| Know why it is built this way | [docs/adr](docs/adr/README.md) |

## License

[MIT](LICENSE). The package for Windows also contains parts of LLVM and MinGW-w64, which have
licenses of their own.
