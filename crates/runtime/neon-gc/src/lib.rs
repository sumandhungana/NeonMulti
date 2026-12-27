//! The garbage collector, as decided in ADR 17.
//!
//! Compiled code keeps the references that it needs after calls on a separate stack, and
//! tells the collector where references are in objects and global variables. This crate
//! creates all managed objects and follows those references. It does not free memory yet.
//! [`check`] verifies that no reference is missing, on request.
//!
//! What the collector knows about the memory of programs comes from compiled code, which has
//! to follow `neon_abi::layout`.

#![allow(
    unsafe_code,
    reason = "reads managed objects and memory shared with compiled code"
)]

pub mod check;
mod heap;
mod layout;
mod roots;

use std::fmt;
use std::ptr::NonNull;

pub use heap::start;
pub use layout::{HeapType, HeapTypeKind};
pub use roots::{Root, neon_root_top, neon_roots, protect};

/// Why an object cannot be created.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    /// The system does not provide more memory.
    OutOfMemory,
    /// The check found a mistake in the compiler or the runtime.
    Broken(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OutOfMemory => f.write_str("out of memory"),
            Self::Broken(problem) => write!(f, "broken memory: {problem}"),
        }
    }
}

impl std::error::Error for Error {}

/// Creates a managed object of `size` bytes, including the header, that is filled with zeros
/// after it.
///
/// This can collect garbage: all other objects that are still needed must be reachable from
/// compiled code or [protected](protect).
///
/// # Errors
///
/// Returns an error if there is not enough memory, or if the check is on and fails.
pub fn allocate(size: usize, header: i64) -> Result<NonNull<u8>, Error> {
    let size = size.max(size_of::<i64>());
    if check::is_on() {
        check::before_allocation()?;
    }
    let memory = neon_memory::allocate(size).ok_or(Error::OutOfMemory)?;
    // SAFETY: the memory is aligned, not used by anything else, and has room for the header.
    unsafe { memory.cast::<i64>().write(header) };
    if check::is_on() {
        check::after_allocation(memory, size);
    }
    Ok(memory)
}
