//! Creates objects, and frees those that a program cannot reach any more.

use std::ptr::NonNull;
use std::sync::{Mutex, MutexGuard, PoisonError};

use neon_memory::{Heap, Unavailable, UnusedMemory};

use crate::layout::HEADER_CONSTANT;
use crate::{Error, heap, roots};

/// Programs that need less than this never collect garbage.
const SMALLEST_LIMIT: usize = 32 << 20;

/// Memory where compiled code creates objects itself. It accesses this by its name.
#[allow(non_upper_case_globals, reason = "the name is part of the ABI")]
#[unsafe(no_mangle)]
pub static neon_unused: UnusedMemory = neon_memory::no_memory();

struct Collector {
    heap: Heap,
    /// Objects that were marked, but whose references were not followed yet. Kept for the next
    /// time, so that it does not have to grow again.
    pending: Vec<NonNull<u8>>,
}

// SAFETY: the objects are on the heap that is next to the list. They have no ties to a thread.
unsafe impl Send for Collector {}

static COLLECTOR: Mutex<Collector> = Mutex::new(Collector {
    heap: Heap::new(SMALLEST_LIMIT, &neon_unused),
    pending: Vec::new(),
});

fn collector() -> MutexGuard<'static, Collector> {
    COLLECTOR.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Creates an object, collecting garbage first if that is due or there is no memory.
pub(crate) fn allocate(size: usize, tag: u32) -> Result<NonNull<u8>, Error> {
    if let Some(object) = neon_memory::allocate_in(&neon_unused, size, tag) {
        return Ok(object);
    }
    collector().with_room(|heap| heap.allocate(size, tag))
}

/// Finds out whether there is memory for an object, and keeps it until the next one is created.
pub(crate) fn has_room(size: usize) -> bool {
    collector().with_room(|heap| heap.request(size)).is_ok()
}

/// Changes how many bytes the heap can have.
pub(crate) fn set_maximum(bytes: usize) {
    collector().heap.set_maximum(bytes);
}

/// Collects garbage now.
pub(crate) fn collect() -> Result<(), Error> {
    collector().collect()
}

/// Stops collecting garbage because the heap is full.
pub(crate) fn never_collect() {
    collector().heap.set_limit(usize::MAX);
}

/// Makes sure that compiled code calls the runtime for every object.
pub(crate) fn see_every_object() {
    collector().heap.prepare_single_objects();
}

/// How many bytes the system provides for managed objects.
#[must_use]
pub fn reserved() -> usize {
    collector().heap.reserved()
}

/// How many of these bytes objects take, including those that can be freed.
#[must_use]
pub fn used() -> usize {
    collector().heap.used()
}

/// How many bytes there can be for managed objects.
#[must_use]
pub fn maximum() -> usize {
    collector().heap.maximum()
}

impl Collector {
    /// Asks the heap for memory, collecting garbage if that is due or there is none.
    fn with_room<T>(
        &mut self,
        ask: impl Fn(&mut Heap) -> Result<T, Unavailable>,
    ) -> Result<T, Error> {
        if let Ok(result) = ask(&mut self.heap) {
            return Ok(result);
        }
        self.collect()?;
        ask(&mut self.heap).map_err(|problem| match problem {
            // There is always room for some objects after a collection.
            Unavailable::LimitReached | Unavailable::OutOfMemory => Error::OutOfMemory,
        })
    }

    fn collect(&mut self) -> Result<(), Error> {
        self.heap.clear_marks();
        for reference in roots::roots().into_iter().chain(heap::globals()) {
            // SAFETY: compiled code keeps nothing but references there, and all objects that
            // these lead to have been marked by earlier collections, so that they still exist.
            unsafe { mark(reference, &mut self.pending) };
        }
        while let Some(object) = self.pending.pop() {
            let pending = &mut self.pending;
            // SAFETY: as above. The same is true for what objects contain.
            let is_valid = unsafe {
                heap::for_each_reference(object.as_ptr(), |reference| mark(reference, pending))
            };
            if !is_valid {
                return Err(Error::Broken("an object has no valid type".to_owned()));
            }
        }
        // SAFETY: the program cannot reach the other objects.
        unsafe { self.heap.free_unmarked() };
        // The heap can double before the next collection.
        let limit = self.heap.remaining().max(SMALLEST_LIMIT);
        self.heap.set_limit(limit);
        Ok(())
    }
}

/// Marks an object and notes that its references have to be followed.
///
/// # Safety
///
/// `reference` must be null or refer to an object that exists.
unsafe fn mark(reference: *mut u8, pending: &mut Vec<NonNull<u8>>) {
    let Some(object) = NonNull::new(reference) else {
        return;
    };
    // SAFETY: every object starts with a header. Those that are not constant are on the heap,
    // and there is only one.
    unsafe {
        let is_constant = object.cast::<u64>().read() & HEADER_CONSTANT != 0;
        if !is_constant && Heap::mark(object) {
            pending.push(object);
        }
    }
}
