//! The garbage collector, as decided in ADR 17.
//!
//! Compiled code keeps the references that it needs after calls on a separate stack, and
//! tells the collector where references are in objects and global variables. This crate
//! creates all managed objects, and frees those that no references lead to. Objects never
//! move. [`check`] verifies that no reference is missing, on request.
//!
//! What the collector knows about the memory of programs comes from compiled code, which has
//! to follow `neon_abi::layout`.

#![allow(
    unsafe_code,
    reason = "reads managed objects and memory shared with compiled code"
)]

pub mod check;
mod collect;
mod heap;
mod layout;
mod roots;

use std::fmt;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicU64, Ordering};

pub use collect::{maximum, neon_unused, reserved, used};
pub use heap::start;
pub use layout::{HeapType, HeapTypeKind};
pub use roots::{
    Others, Root, add_others, forget_roots, neon_root_top, neon_roots, protect, restore_roots,
    resume, suspend, suspend_new, take_roots,
};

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

/// How many allocations there are between two forced collections, or 0 for none.
static INTERVAL: AtomicU64 = AtomicU64::new(0);
static ALLOCATIONS: AtomicU64 = AtomicU64::new(0);

/// Collects garbage at every so many allocations, even if there is enough memory. This is for
/// tests.
pub fn collect_at_every(allocations: u64) {
    collect::see_every_object();
    INTERVAL.store(allocations, Ordering::Relaxed);
}

/// Limits how many bytes managed objects can take in total.
pub fn set_maximum(bytes: usize) {
    collect::set_maximum(bytes);
}

/// Returns whether there is memory for an object of `size` bytes. It is kept until the next
/// object is created. Like [`allocate`], this can collect garbage.
#[must_use]
pub fn has_room(size: usize) -> bool {
    collect::has_room(size)
}

/// Creates a managed object of `size` bytes, including the header, that is filled with zeros
/// after it. The header contains the number of a heap type.
///
/// This can collect garbage: all other objects that are still needed must be reachable from
/// compiled code or [protected](protect).
///
/// # Errors
///
/// Returns an error if there is not enough memory, or if the check is on and fails.
pub fn allocate(size: usize, heap_type: u32) -> Result<NonNull<u8>, Error> {
    let interval = INTERVAL.load(Ordering::Relaxed);
    if interval != 0 {
        return allocate_for_tests(size, heap_type, interval);
    }
    collect::allocate(size, heap_type)
}

#[cold]
fn allocate_for_tests(size: usize, heap_type: u32, interval: u64) -> Result<NonNull<u8>, Error> {
    let count = ALLOCATIONS.fetch_add(1, Ordering::Relaxed) + 1;
    let is_due = count.is_multiple_of(interval);
    if !check::is_on() {
        if is_due {
            collect::collect()?;
        }
        return collect::allocate(size, heap_type);
    }
    if is_due {
        check::overwrite_unreachable()?;
    }
    let object = collect::allocate(size, heap_type)?;
    check::add(object, size);
    Ok(object)
}
