//! The operating system services that the NeonMulti runtime uses.
//!
//! Everything that differs between operating systems belongs here, so that the
//! rest of the runtime does not depend on any of them.

use std::io::{self, Write};

/// The character sequence that ends a line of text output.
pub const LINE_SEPARATOR: &str = if cfg!(windows) { "\r\n" } else { "\n" };

/// Writes bytes to standard output, which may buffer them.
///
/// # Errors
///
/// Fails if the operating system rejects the output.
pub fn write_stdout(bytes: &[u8]) -> io::Result<()> {
    io::stdout().write_all(bytes)
}

/// Passes buffered standard output to the operating system.
///
/// # Errors
///
/// Fails if the operating system rejects the output.
pub fn flush_stdout() -> io::Result<()> {
    io::stdout().flush()
}

/// Writes bytes to standard error.
///
/// # Errors
///
/// Fails if the operating system rejects the output.
pub fn write_stderr(bytes: &[u8]) -> io::Result<()> {
    io::stderr().write_all(bytes)
}

/// Ends the process.
pub fn exit(code: i32) -> ! {
    std::process::exit(code)
}
