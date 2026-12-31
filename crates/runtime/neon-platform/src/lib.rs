//! The operating system services that the NeonMulti runtime uses.
//!
//! Everything that differs between operating systems belongs here, so that the
//! rest of the runtime does not depend on any of them.

pub mod fiber;
mod random;

pub use random::random;

use std::io::{self, BufRead, Write};
use std::sync::OnceLock;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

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

/// Reads a line from standard input, including the characters that end it. The result is
/// empty at the end of the input.
///
/// # Errors
///
/// Fails if the operating system cannot provide the input.
pub fn read_line() -> io::Result<Vec<u8>> {
    let mut line = Vec::new();
    io::stdin().lock().read_until(b'\n', &mut line)?;
    Ok(line)
}

/// Returns the milliseconds since the beginning of 1970.
#[must_use]
pub fn milliseconds() -> i64 {
    let time = SystemTime::now().duration_since(UNIX_EPOCH);
    time.map_or(0, |time| {
        i64::try_from(time.as_millis()).unwrap_or(i64::MAX)
    })
}

/// Returns the nanoseconds since the first call.
#[must_use]
pub fn nanoseconds() -> i64 {
    static START: OnceLock<Instant> = OnceLock::new();
    let start = START.get_or_init(Instant::now);
    i64::try_from(start.elapsed().as_nanos()).unwrap_or(i64::MAX)
}

/// Returns the number of processors that the program can use.
#[must_use]
pub fn processors() -> usize {
    std::thread::available_parallelism().map_or(1, std::num::NonZero::get)
}

/// Ends the process.
pub fn exit(code: i32) -> ! {
    std::process::exit(code)
}
