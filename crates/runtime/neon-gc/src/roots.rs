//! The stack of references that compiled code keeps.

use std::ptr::{NonNull, null_mut};
use std::sync::atomic::{AtomicPtr, Ordering};

use crate::layout::ROOT_CAPACITY;

/// A managed reference that can be null.
type Slot = AtomicPtr<u8>;

/// Memory for the stack of references. Compiled code accesses it by this name.
#[allow(non_upper_case_globals, reason = "the name is part of the ABI")]
#[unsafe(no_mangle)]
pub static neon_roots: [Slot; ROOT_CAPACITY] =
    [const { AtomicPtr::new(null_mut()) }; ROOT_CAPACITY];

/// The first unused element of [`neon_roots`]. A function of compiled code moves it up when it
/// starts, after filling the elements below, and back when it returns.
#[allow(non_upper_case_globals, reason = "the name is part of the ABI")]
#[unsafe(no_mangle)]
pub static neon_root_top: AtomicPtr<Slot> =
    AtomicPtr::new((&raw const neon_roots).cast_mut().cast());

/// The references in use.
pub(crate) fn roots() -> impl Iterator<Item = *mut u8> {
    let start = neon_roots.as_ptr().addr();
    let used = (neon_root_top.load(Ordering::Relaxed).addr() - start) / size_of::<Slot>();
    neon_roots
        .iter()
        .take(used)
        .map(|slot| slot.load(Ordering::Relaxed))
}

/// Keeps an object alive until it is dropped, for code of the runtime that creates several.
/// Must be dropped in the reverse order of creation, as variables are.
#[derive(Debug)]
#[must_use = "the object is only protected as long as this exists"]
pub struct Root {
    previous: *mut Slot,
}

/// Keeps an object alive while the result exists.
pub fn protect(object: NonNull<u8>) -> Root {
    let previous = neon_root_top.load(Ordering::Relaxed);
    let position = (previous.addr() - neon_roots.as_ptr().addr()) / size_of::<Slot>();
    // Compiled code leaves room for this; see `neon_abi::layout::ROOT_RESERVE`.
    neon_roots[position].store(object.as_ptr(), Ordering::Relaxed);
    neon_root_top.store(previous.wrapping_add(1), Ordering::Relaxed);
    Root { previous }
}

impl Drop for Root {
    fn drop(&mut self) {
        neon_root_top.store(self.previous, Ordering::Relaxed);
    }
}
