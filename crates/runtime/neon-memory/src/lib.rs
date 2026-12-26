//! The managed heap.
//!
//! Memory is only ever allocated, not freed: there is no garbage collector yet. See
//! ADR 11. Allocation is behind [`allocate`], so that adding one does not affect the
//! callers.

#![allow(unsafe_code, reason = "hands out raw memory")]

use std::alloc::{Layout, alloc_zeroed};
use std::ptr::NonNull;
use std::sync::{Mutex, PoisonError};

/// The alignment of all objects.
pub const ALIGNMENT: usize = 8;

/// How much to request from the system at a time.
const CHUNK_SIZE: usize = 8 << 20;

/// Unused memory at the end of the current chunk, as addresses.
struct Chunk {
    next: usize,
    end: usize,
}

static CHUNK: Mutex<Chunk> = Mutex::new(Chunk { next: 0, end: 0 });

/// Allocates memory that is aligned to [`ALIGNMENT`], filled with zeros and never
/// freed. Returns `None` if there is not enough.
#[must_use]
pub fn allocate(size: usize) -> Option<NonNull<u8>> {
    let size = size.max(1).checked_next_multiple_of(ALIGNMENT)?;
    // A quarter at most is wasted when a chunk is replaced.
    if size > CHUNK_SIZE / 4 {
        return request(size);
    }
    let mut chunk = CHUNK.lock().unwrap_or_else(PoisonError::into_inner);
    if chunk.end - chunk.next < size {
        let start = request(CHUNK_SIZE)?.as_ptr().expose_provenance();
        *chunk = Chunk {
            next: start,
            end: start + CHUNK_SIZE,
        };
    }
    let address = chunk.next;
    chunk.next += size;
    NonNull::new(std::ptr::with_exposed_provenance_mut(address))
}

/// Requests memory from the system. The size must not be zero.
fn request(size: usize) -> Option<NonNull<u8>> {
    let layout = Layout::from_size_align(size, ALIGNMENT).ok()?;
    // SAFETY: the size of the layout is not zero.
    NonNull::new(unsafe { alloc_zeroed(layout) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allocations_are_zeroed_aligned_and_separate() {
        let mut addresses = Vec::new();
        for size in [
            0,
            1,
            7,
            8,
            9,
            1000,
            CHUNK_SIZE / 4,
            CHUNK_SIZE,
            3 * CHUNK_SIZE,
        ]
        .repeat(5)
        {
            let memory = allocate(size).unwrap().as_ptr();
            assert_eq!(memory.addr() % ALIGNMENT, 0);
            // SAFETY: `memory` points to `size` bytes that nothing else uses.
            let bytes = unsafe { std::slice::from_raw_parts_mut(memory, size) };
            assert!(bytes.iter().all(|&byte| byte == 0));
            bytes.fill(0xff);
            addresses.push((memory.addr(), size.max(1)));
        }
        addresses.sort_unstable();
        for pair in addresses.windows(2) {
            assert!(pair[0].0 + pair[0].1 <= pair[1].0);
        }
    }

    #[test]
    fn impossible_sizes_are_refused() {
        assert_eq!(allocate(usize::MAX), None);
        assert_eq!(allocate(usize::MAX / 2), None);
    }
}
