//! Memory for managed objects.
//!
//! A [`Heap`] hands out memory, and takes back that of all objects which were not
//! [marked](Heap::mark). It does not know what objects contain or which ones are needed;
//! that is up to the garbage collector.
//!
//! Small objects are in blocks for one size each. A block has a bit for every object that was
//! marked. Free memory is not collected in lists. Instead, new objects are placed where bits
//! are missing, so objects that are not needed any more never have to be visited. Large
//! objects have memory of their own, which goes back to the system.

#![allow(unsafe_code, reason = "hands out raw memory")]

mod block;
mod large;

use std::alloc::{Layout, alloc_zeroed};
use std::ptr::NonNull;

use block::{BLOCK_SIZE, Block};
use large::Large;

/// The alignment of all objects.
pub const ALIGNMENT: usize = 8;

/// The size of what every object starts with. The lower half is the tag that was given for the
/// object, and the upper half belongs to the heap.
pub const HEADER: usize = 8;

/// Set in the header of objects that are not in blocks.
const LARGE: u64 = 1 << 33;

/// How much to request from the system for blocks at a time.
const CHUNK_SIZE: usize = 8 << 20;

/// Objects that are larger get memory of their own.
const LARGEST_SMALL: usize = 8 << 10;

/// Up to this size, there are blocks for every multiple of the alignment.
const LARGEST_EXACT: usize = 128;

const CLASS_COUNT: usize = 40;

/// The sizes of objects that there are blocks for. From one to the next they grow by a quarter
/// at most, which limits the memory that is wasted.
const CLASS_SIZES: [usize; CLASS_COUNT] = {
    let mut sizes = [0; CLASS_COUNT];
    let mut index = 0;
    let mut size = 0;
    while index < CLASS_COUNT {
        // Four steps for each power of two, but at least the alignment.
        let step = if size < LARGEST_EXACT {
            ALIGNMENT
        } else {
            (1 << size.ilog2()) / 4
        };
        size += step;
        sizes[index] = size;
        index += 1;
    }
    sizes
};

/// The position in [`CLASS_SIZES`] for each size, in units of the alignment.
const CLASSES: [u8; LARGEST_SMALL / ALIGNMENT + 1] = {
    let mut classes = [0; LARGEST_SMALL / ALIGNMENT + 1];
    let mut class = 0;
    let mut units = 0;
    while units < classes.len() {
        if units * ALIGNMENT > CLASS_SIZES[class as usize] {
            class += 1;
        }
        classes[units] = class;
        units += 1;
    }
    classes
};

/// Why memory for an object is not available.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unavailable {
    /// Enough objects were created that it is worth looking for some that can be freed.
    LimitReached,
    /// The system does not provide more memory.
    OutOfMemory,
}

/// The blocks for objects of one size.
#[derive(Clone, Copy)]
struct Class {
    /// The addresses of unused memory in the current block, filled with zeros.
    next: usize,
    end: usize,
    /// The block that objects are placed in, and where in it to look for more unused memory.
    current: Option<(NonNull<Block>, usize)>,
    /// The first of the other blocks that may have unused memory.
    available: Option<NonNull<Block>>,
}

impl Class {
    const NEW: Self = Self {
        next: 0,
        end: 0,
        current: None,
        available: None,
    };
}

/// Memory for managed objects.
pub struct Heap {
    classes: [Class; CLASS_COUNT],
    /// All blocks that have objects.
    blocks: Vec<NonNull<Block>>,
    /// Blocks that can be used for objects of any size.
    empty: Vec<NonNull<Block>>,
    /// The addresses of memory for blocks that were never used.
    unused: usize,
    unused_end: usize,
    large: Vec<NonNull<Large>>,
    /// How many bytes were made available for objects since the last collection.
    allocated: usize,
    /// How many can be until [`Unavailable::LimitReached`].
    limit: usize,
    /// How many bytes came from the system.
    reserved: usize,
    /// How many the objects took that were left after the last collection.
    remaining: usize,
}

// SAFETY: the heap owns all its blocks and large objects. They have no ties to a thread.
unsafe impl Send for Heap {}

impl Heap {
    /// Creates a heap that asks for a collection after `limit` bytes.
    #[must_use]
    pub const fn new(limit: usize) -> Self {
        Self {
            classes: [Class::NEW; CLASS_COUNT],
            blocks: Vec::new(),
            empty: Vec::new(),
            unused: 0,
            unused_end: 0,
            large: Vec::new(),
            allocated: 0,
            limit,
            reserved: 0,
            remaining: 0,
        }
    }

    /// Changes after how many bytes the heap asks for a collection.
    pub const fn set_limit(&mut self, limit: usize) {
        self.limit = limit;
    }

    /// How many bytes the heap got from the system and did not return.
    #[must_use]
    pub const fn reserved(&self) -> usize {
        self.reserved
    }

    /// How many bytes the objects took that were left after the last collection.
    #[must_use]
    pub const fn remaining(&self) -> usize {
        self.remaining
    }

    /// Creates an object of `size` bytes including its header, which contains `tag`. The rest
    /// is filled with zeros.
    ///
    /// # Errors
    ///
    /// Returns an error if a collection should come first, or if there is no memory.
    pub fn allocate(&mut self, size: usize, tag: u32) -> Result<NonNull<u8>, Unavailable> {
        let size = size.max(HEADER);
        if size > LARGEST_SMALL {
            return self.allocate_large(size, tag);
        }
        let class = usize::from(CLASSES[size.div_ceil(ALIGNMENT)]);
        let size = CLASS_SIZES[class];
        while self.classes[class].next == self.classes[class].end {
            self.find_unused(class)?;
        }
        let address = self.classes[class].next;
        self.classes[class].next += size;
        let object = std::ptr::with_exposed_provenance_mut::<u8>(address);
        // SAFETY: the memory is unused, aligned and large enough, and not at address zero.
        unsafe {
            object.cast::<u64>().write(tag.into());
            Ok(NonNull::new_unchecked(object))
        }
    }

    fn allocate_large(&mut self, size: usize, tag: u32) -> Result<NonNull<u8>, Unavailable> {
        if self.allocated >= self.limit {
            return Err(Unavailable::LimitReached);
        }
        let large = Large::new(size).ok_or(Unavailable::OutOfMemory)?;
        self.large.push(large);
        self.allocated = self.allocated.saturating_add(size);
        self.reserved += size;
        let object = Large::object(large);
        // SAFETY: the object is new and has room for its header.
        unsafe { object.cast::<u64>().write(u64::from(tag) | LARGE) };
        Ok(object)
    }

    /// Finds unused memory for a class, or at least gets closer to it.
    fn find_unused(&mut self, class: usize) -> Result<(), Unavailable> {
        let state = &mut self.classes[class];
        if let Some((block, position)) = state.current {
            // SAFETY: all blocks of the heap are valid, and nothing else accesses them now. What
            // is not marked is unused, and nothing was placed from `position` on.
            let Some(range) = (unsafe { Block::take_unused(block, position) }) else {
                state.current = None;
                return Ok(());
            };
            let start = block.as_ptr().expose_provenance();
            (state.next, state.end) = (start + range.start, start + range.end);
            state.current = Some((block, range.end));
            self.allocated = self.allocated.saturating_add(range.len());
            return Ok(());
        }
        if let Some(block) = state.available {
            // SAFETY: as above.
            state.available = unsafe { (*block.as_ptr()).following };
            state.current = Some((block, 0));
            return Ok(());
        }
        if self.allocated >= self.limit {
            return Err(Unavailable::LimitReached);
        }
        let (block, is_new) = match self.empty.pop() {
            Some(block) => (block, false),
            None => (self.new_block()?, true),
        };
        // SAFETY: the block belongs to the heap and has no objects. Unless it is new, it was
        // used before.
        unsafe { Block::prepare(block, CLASS_SIZES[class], is_new) };
        self.blocks.push(block);
        self.classes[class].current = Some((block, 0));
        Ok(())
    }

    fn new_block(&mut self) -> Result<NonNull<Block>, Unavailable> {
        if self.unused == self.unused_end {
            let layout = Layout::from_size_align(CHUNK_SIZE, BLOCK_SIZE);
            let layout = layout.map_err(|_| Unavailable::OutOfMemory)?;
            // SAFETY: the size is not zero.
            let chunk = NonNull::new(unsafe { alloc_zeroed(layout) });
            let chunk = chunk.ok_or(Unavailable::OutOfMemory)?;
            self.unused = chunk.as_ptr().expose_provenance();
            self.unused_end = self.unused + CHUNK_SIZE;
            self.reserved += CHUNK_SIZE;
        }
        let block = std::ptr::with_exposed_provenance_mut(self.unused);
        self.unused += BLOCK_SIZE;
        NonNull::new(block).ok_or(Unavailable::OutOfMemory)
    }

    /// Forgets all marks. After this, the objects that are still needed have to be marked, and
    /// then [`Heap::free_unmarked`] has to be called before anything else.
    pub fn clear_marks(&mut self) {
        for &block in &self.blocks {
            // SAFETY: all blocks of the heap are valid, and nothing else accesses them now.
            unsafe { Block::clear_marks(block) };
        }
        for &large in &self.large {
            // SAFETY: the same is true for large objects.
            unsafe { (*large.as_ptr()).is_marked = false };
        }
    }

    /// Marks an object, and returns whether it was not marked before.
    ///
    /// # Safety
    ///
    /// The object must be from a heap that has not freed it, and nothing else may access that
    /// heap at the same time.
    #[must_use]
    pub unsafe fn mark(object: NonNull<u8>) -> bool {
        // SAFETY: guaranteed by the caller. The header tells which kind of object it is.
        unsafe {
            if object.cast::<u64>().read() & LARGE != 0 {
                let large = Large::of(object).as_ptr();
                return !std::mem::replace(&mut (*large).is_marked, true);
            }
            Block::mark(object)
        }
    }

    /// Frees all objects that are not marked.
    ///
    /// # Safety
    ///
    /// They must not be used any more.
    pub unsafe fn free_unmarked(&mut self) {
        let mut remaining = 0;
        self.classes.fill(Class::NEW);
        let (classes, empty) = (&mut self.classes, &mut self.empty);
        // The first blocks are used first, so that the last ones become empty.
        for &block in self.blocks.iter().rev() {
            // SAFETY: all blocks of the heap are valid, and nothing else accesses them now.
            let state = unsafe { &mut *block.as_ptr() };
            remaining += state.marked_bytes();
            if state.is_empty() {
                empty.push(block);
            } else if !state.is_full() {
                let class = &mut classes[usize::from(CLASSES[state.size() / ALIGNMENT])];
                state.following = class.available.replace(block);
            }
        }
        // SAFETY: as above.
        self.blocks
            .retain(|block| unsafe { !(*block.as_ptr()).is_empty() });
        let reserved = &mut self.reserved;
        self.large.retain(|&large| {
            // SAFETY: the heap owns the object. If it is not marked, nothing uses it any more
            // and it is removed from the list.
            unsafe {
                let size = (*large.as_ptr()).size;
                if (*large.as_ptr()).is_marked {
                    remaining += size;
                    return true;
                }
                *reserved -= size;
                Large::free(large);
                false
            }
        });
        self.allocated = 0;
        self.remaining = remaining;
    }
}

#[cfg(test)]
mod tests;
