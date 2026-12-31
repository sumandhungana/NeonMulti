# Getting started

## 1. Install

### Windows

1. Get `neon-<version>-windows-x64.zip` and extract the whole file.
2. Double-click `install.cmd`. It needs no administrator rights.
3. Open a new terminal.

Everything is included: you do not need Rust, clang or a JDK. To update, install a newer
version in the same way. To remove it, double-click `uninstall.cmd` in
`%LOCALAPPDATA%\Programs\Neon`.

### macOS and Linux

There is no package yet; [build it yourself](#build-neonmulti-yourself).

## 2. Run a program

```sh
neon run Main.java                        # compile and run
neon run Echo.java one two                # with arguments for the program
neon run                                  # the Java project in the current folder
neon run path/to/project                  # or in another one
neon build Main.java -o main.exe          # create an executable
neon fetch                                # download the libraries of a project
neon languages                            # list the languages
```

A Java program can have several files. Name the one with `main`, and the others are found by
their packages: the class `shop.model.Item` is in `shop/model/Item.java`, next to
`shop/Main.java`.

### Projects for Maven and Gradle

In the folder with `pom.xml`, `build.gradle` or `build.gradle.kts`, no file has to be named:

```text
crud/
  pom.xml
  src/main/java/com/example/crud/App.java
  src/main/java/com/example/crud/model/User.java
  src/main/java/com/example/crud/repository/UserRepository.java
  src/main/java/com/example/crud/service/UserService.java

> cd crud
> neon fetch      # only if the project uses libraries
> neon run
```

If several classes have a `main` method, the build file decides, or you name the file. Neither
Maven, Gradle nor a JDK is needed. The version of Java in the build file does not matter. What works
is described in [java.md](java.md).

The executable that `neon build` creates also runs on computers without `neon`.

## 3. Follow a compilation

`--trace` shows which language was recognized and how long each stage took:

```text
> neon run --trace examples/Main.java
[neon] language Java (examples/Main.java)
[neon] parse    0.4 ms
[neon] check    0.2 ms
[neon] lower    0.2 ms
[neon] verify   0.1 ms
[neon] llvm     0.2 ms
[neon] clang    225.6 ms
Hello from Java on NeonMulti
```

To see what a stage produced:

```sh
neon emit nir examples/Main.java   # after "lower"
neon emit llvm examples/Main.java  # after "llvm"
```

Each line of NIR ends with the place in the source code that it came from:
`loc(file:line:column)`.

## If something goes wrong

| Message | Solution |
|---|---|
| `out of memory` | The program needs more memory than the system provides, or than `NEON_MAX_HEAP_MB` allows |
| `neon` is not recognized | Open a new terminal after installing |
| `cannot run clang` | Install `neon` again. If you build it yourself, set `NEON_CLANG` and open a new terminal |
| `runtime library not found` | Install `neon` again. If you build it yourself, run `cargo build --workspace` |
| `the project can start with several files` | Name one of the files that the message lists |
| `not supported yet: ...` | See [java.md](java.md) for what works |
| `clang failed`, with undefined symbols on Windows | Rust and clang must match: both GNU, or both MSVC |
| `internal compiler error` | This is a bug in NeonMulti. Please report the program |

## Build NeonMulti yourself

This is only for working on NeonMulti, or where there is no package.

### Install the tools

You need Rust 1.88 or newer, and `clang`. No JDK is needed.

#### Windows (tested)

1. Install Rust with [rustup](https://rustup.rs), choosing the GNU toolchain, which
   does not need Visual Studio:

   ```powershell
   .\rustup-init.exe --default-host x86_64-pc-windows-gnu
   ```

2. Download `llvm-mingw-<version>-ucrt-x86_64.zip` from
   [llvm-mingw](https://github.com/mstorsjo/llvm-mingw/releases) and extract it, for
   example to `%LOCALAPPDATA%\Programs\llvm-mingw`.
3. Tell NeonMulti where `clang` is. Do not add the folder to `PATH`: its tools can
   get in the way of Rust's own linker.

   ```powershell
   [Environment]::SetEnvironmentVariable('NEON_CLANG',
       "$env:LOCALAPPDATA\Programs\llvm-mingw\bin\clang.exe", 'User')
   ```

4. If the project is in a synchronized folder such as OneDrive, keep build files out
   of it:

   ```powershell
   [Environment]::SetEnvironmentVariable('CARGO_TARGET_DIR',
       "$env:LOCALAPPDATA\neon-target", 'User')
   ```

5. Open a new terminal, so that it sees these settings.

#### macOS and Linux (not tested yet)

Install Rust with rustup, and `clang` with `xcode-select --install` or the package
manager. `NEON_CLANG` is only needed if `clang` is not on the `PATH`.

### Build

In the project folder:

```sh
cargo build --workspace
```

Always build the whole workspace. `neon` expects the runtime library next to itself,
and building only `neon-cli` does not create it.

`neon` is now in `target/debug`, or in `debug` inside `CARGO_TARGET_DIR` if that is
set. The commands below assume that it is on the `PATH`. For the current PowerShell
window:

```powershell
$env:Path += ";$env:CARGO_TARGET_DIR\debug"
```

### Create the package for users

```powershell
powershell -ExecutionPolicy Bypass -File packaging\windows\package.ps1
```

This builds `neon`, adds the parts of llvm-mingw that it needs, checks that the result
works without Rust and clang, and writes the zip file to `%LOCALAPPDATA%\neon-package`.
