//! The `neon` command-line interface, which also plugs the adapters into the
//! compiler.

mod languages;
mod trace;

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use neon_codegen_llvm::Llvm;
use neon_compiler::Compiler;
use neon_compiler::ports::{AdapterError, Observer, Silent, Source};
use neon_linker::{Clang, EXECUTABLE_SUFFIX, TemporaryDirectory};
use neon_nir::NirVersion;

const USAGE: &str = "\
NeonMulti native compiler

Usage:
  neon run <FILE>                  Compile a program and run it
  neon build <FILE> [-o <OUTPUT>]  Compile a program to a native executable
  neon emit nir <FILE>             Print the NIR of a program
  neon emit llvm <FILE>            Print the LLVM IR of a program
  neon languages                   List the source languages

The language is chosen by the extension of FILE.

Options:
  --trace          Show the language and each stage while compiling
  -h, --help       Print this help
  -V, --version    Print version information

Environment:
  NEON_CLANG       The clang executable to use, if not `clang` on the path
  NEON_RUNTIME     The runtime library to link, if not the one next to neon";

/// What the command line asked for.
#[derive(Debug, PartialEq, Eq)]
enum Command {
    Help,
    Version,
    Languages,
    Run(PathBuf),
    Build {
        source: PathBuf,
        output: Option<PathBuf>,
    },
    EmitNir(PathBuf),
    EmitLlvm(PathBuf),
}

/// Parses the arguments that follow the program name.
fn parse_arguments(arguments: &[OsString]) -> Result<Command, String> {
    let texts: Vec<&str> = arguments
        .iter()
        .map(|argument| argument.to_str().unwrap_or_default())
        .collect();
    let path = |index: usize| PathBuf::from(&arguments[index]);
    match texts[..] {
        [] | ["-h" | "--help"] => Ok(Command::Help),
        ["-V" | "--version"] => Ok(Command::Version),
        ["languages"] => Ok(Command::Languages),
        ["run", _] => Ok(Command::Run(path(1))),
        ["build", _] => Ok(Command::Build {
            source: path(1),
            output: None,
        }),
        ["build", _, "-o", _] => Ok(Command::Build {
            source: path(1),
            output: Some(path(3)),
        }),
        ["build", "-o", _, _] => Ok(Command::Build {
            source: path(3),
            output: Some(path(2)),
        }),
        ["emit", "nir", _] => Ok(Command::EmitNir(path(2))),
        ["emit", "llvm", _] => Ok(Command::EmitLlvm(path(2))),
        [command @ ("run" | "build" | "emit" | "languages"), ..] => {
            Err(format!("wrong arguments for `{command}`"))
        }
        [other, ..] => Err(format!("unknown command `{other}`")),
    }
}

/// The executable that `build` creates in the current directory by default.
fn default_output(source: &Path) -> PathBuf {
    let mut name = source.file_stem().unwrap_or_default().to_owned();
    name.push(EXECUTABLE_SUFFIX);
    PathBuf::from(name)
}

/// Reads a source file and passes it to `compile` with a ready compiler.
fn compile<T, E: Into<AdapterError>>(
    path: &Path,
    observer: &dyn Observer,
    compile: impl FnOnce(&Compiler<'_>, &Source<'_>) -> Result<T, E>,
) -> Result<T, AdapterError> {
    languages::check_planned(path)?;
    let frontends = languages::frontends();
    let compiler = Compiler {
        frontends: &frontends,
        generator: &Llvm,
        linker: &Clang,
        observer,
    };
    compiler.frontend_for(path)?;
    let text =
        std::fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
    compile(&compiler, &Source { path, text: &text }).map_err(Into::into)
}

/// Compiles a program, runs it and returns its exit code.
fn run(source: &Path, observer: &dyn Observer) -> Result<i32, AdapterError> {
    let directory = TemporaryDirectory::new()?;
    let program = directory.path().join(default_output(source));
    compile(source, observer, |compiler, source| {
        compiler.build(source, &program)
    })?;
    let status = std::process::Command::new(&program)
        .status()
        .map_err(|error| format!("{}: {error}", program.display()))?;
    // There is no code if a signal ended the program.
    Ok(status.code().unwrap_or(1))
}

/// Executes a command and returns the exit code.
fn execute(command: Command, observer: &dyn Observer) -> Result<i32, AdapterError> {
    match command {
        Command::Help => println!("{USAGE}"),
        Command::Version => println!(
            "neon {} (NIR {})",
            env!("CARGO_PKG_VERSION"),
            NirVersion::CURRENT
        ),
        Command::Languages => print!("{}", languages::overview()),
        Command::Run(source) => return run(&source, observer),
        Command::Build { source, output } => {
            let output = output.unwrap_or_else(|| default_output(&source));
            compile(&source, observer, |compiler, source| {
                compiler.build(source, &output)
            })?;
        }
        Command::EmitNir(source) => {
            print!(
                "{}",
                compile(&source, observer, |compiler, source| compiler
                    .to_nir(source))?
            );
        }
        Command::EmitLlvm(source) => {
            print!(
                "{}",
                compile(&source, observer, |compiler, source| compiler
                    .to_code(source))?
            );
        }
    }
    Ok(0)
}

fn main() -> ExitCode {
    let mut arguments: Vec<OsString> = std::env::args_os().skip(1).collect();
    let count = arguments.len();
    arguments.retain(|argument| argument != "--trace");
    let observer: &dyn Observer = if arguments.len() < count {
        &trace::Printer
    } else {
        &Silent
    };
    let command = match parse_arguments(&arguments) {
        Ok(command) => command,
        Err(message) => {
            eprintln!("error: {message}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    match execute(command, observer) {
        Ok(0) => ExitCode::SUCCESS,
        // `ExitCode` is limited to 8 bits, but programs on Windows are not.
        Ok(code) => std::process::exit(code),
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(arguments: &[&str]) -> Result<Command, String> {
        let arguments: Vec<OsString> = arguments.iter().map(OsString::from).collect();
        parse_arguments(&arguments)
    }

    #[test]
    fn parses_commands() {
        assert_eq!(parse(&[]), Ok(Command::Help));
        assert_eq!(parse(&["--version"]), Ok(Command::Version));
        assert_eq!(parse(&["run", "a.java"]), Ok(Command::Run("a.java".into())));
        let build = |output: Option<&str>| {
            Ok(Command::Build {
                source: "a.nir".into(),
                output: output.map(PathBuf::from),
            })
        };
        assert_eq!(parse(&["build", "a.nir"]), build(None));
        assert_eq!(parse(&["build", "a.nir", "-o", "b"]), build(Some("b")));
        assert_eq!(parse(&["build", "-o", "b", "a.nir"]), build(Some("b")));
        let emit = Command::EmitLlvm("a.nir".into());
        assert_eq!(parse(&["emit", "llvm", "a.nir"]), Ok(emit));
    }

    #[test]
    fn rejects_unknown_and_incomplete_commands() {
        for arguments in [
            &["frob"][..],
            &["build"],
            &["run", "a", "b"],
            &["emit", "x", "a"],
        ] {
            assert!(parse(arguments).is_err(), "{arguments:?}");
        }
    }
}
