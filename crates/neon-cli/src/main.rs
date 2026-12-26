//! The `neon` command-line interface.
//!
//! Only `--help` and `--version` exist so far. `neon build` arrives with the
//! native code generation milestone.

use std::process::ExitCode;

use neon_nir::NirVersion;

const USAGE: &str = "\
NeonMulti native compiler

Usage: neon <OPTION>

Options:
  -h, --help       Print this help
  -V, --version    Print version information";

/// What the command line asked for.
#[derive(Debug, PartialEq, Eq)]
enum Command {
    Help,
    Version,
}

/// Parses the arguments that follow the program name.
fn parse_arguments(arguments: &[String]) -> Result<Command, String> {
    match arguments {
        [] => Ok(Command::Help),
        [argument] => match argument.as_str() {
            "-h" | "--help" => Ok(Command::Help),
            "-V" | "--version" => Ok(Command::Version),
            other => Err(format!("unknown argument `{other}`")),
        },
        [_, extra, ..] => Err(format!("unexpected argument `{extra}`")),
    }
}

fn main() -> ExitCode {
    // Lossy conversion: `std::env::args` panics on non-Unicode arguments.
    let arguments: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|argument| argument.to_string_lossy().into_owned())
        .collect();
    match parse_arguments(&arguments) {
        Ok(Command::Help) => println!("{USAGE}"),
        Ok(Command::Version) => println!(
            "neon {} (NIR {})",
            env!("CARGO_PKG_VERSION"),
            NirVersion::CURRENT
        ),
        Err(message) => {
            eprintln!("error: {message}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(arguments: &[&str]) -> Result<Command, String> {
        let arguments: Vec<String> = arguments.iter().map(ToString::to_string).collect();
        parse_arguments(&arguments)
    }

    #[test]
    fn recognises_supported_options() {
        assert_eq!(parse(&[]), Ok(Command::Help));
        assert_eq!(parse(&["-h"]), Ok(Command::Help));
        assert_eq!(parse(&["--version"]), Ok(Command::Version));
    }

    #[test]
    fn rejects_unknown_and_extra_arguments() {
        assert!(parse(&["build"]).is_err());
        assert!(parse(&["--version", "extra"]).is_err());
    }
}
