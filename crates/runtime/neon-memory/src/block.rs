//! Blocks for objects of one size.

use std::ops::Range;
use std::ptr::NonNull;

use crate::ALIGNMENT;

/// The size of a block, and its alignment. That leads from an object to its block.
pub(crate) const BLOCK_SIZE: usize = 64 << 10;

/// The offset of the first object.
const START: usize = size_of::<Block>();

const WORDS: usize = BLOCK_SIZE / ALIGNMENT / 64;

/// The start of a block.
#[repr(C)]
pub(crate) struct Block {
    /// The size of each object.
    size: usize,
    /// How many objects are marked.
    marked: usize,
    /// Another block of the same kind that may have unused memory.
    pub(crate) following: Option<NonNull<Block>>,
    /// Whether what is not marked may contain old objects.
    is_dirty: bool,
    /// A bit for each address where an object could start. It is set for marked ones.
    marks: [u64; WORDS],
}

const fn position(offset: usize) -> (usize, u64) {
    let index = offset / ALIGNMENT;
    (index / 64, 1 << (index % 64))
}

impl Block {
    /// Makes a block without objects ready for those of a size.
    ///
    /// # Safety
    ///
    /// `block` must be the start of [`BLOCK_SIZE`] bytes that nothing uses and that are aligned
    /// to that. They must be filled with zeros if `is_new` is true.
    pub(crate) unsafe fn prepare(block: NonNull<Self>, size: usize, is_new: bool) {
        // SAFETY: guaranteed by the caller.
        unsafe {
            block.write(Self {
                size,
                marked: 0,
                following: None,
                is_dirty: !is_new,
                marks: [0; WORDS],
            });
        }
    }

    pub(crate) const fn size(&self) -> usize {
        self.size
    }

    pub(crate) const fn is_empty(&self) -> bool {
        self.marked == 0
    }

    pub(crate) const fn is_full(&self) -> bool {
        self.marked == (BLOCK_SIZE - START) / self.size
    }

    pub(crate) const fn marked_bytes(&self) -> usize {
        self.marked * self.size
    }

    /// Finds the next objects in a row that are not marked, from the offset where the last
    /// ones ended or 0. Fills their memory with zeros and returns its offsets.
    ///
    /// # Safety
    ///
    /// The block must be ready, and nothing may use what is not marked from the offset on.
    pub(crate) unsafe fn take_unused(block: NonNull<Self>, from: usize) -> Option<Range<usize>> {
        // SAFETY: the block is ready.
        let (size, is_dirty, marks) = unsafe {
            let block = block.as_ref();
            (block.size, block.is_dirty, &block.marks)
        };
        let is_marked = |offset: usize| {
            let (word, bit) = position(offset);
            marks[word] & bit != 0
        };
        let has_room = |offset: usize| offset + size <= BLOCK_SIZE;
        let mut start = from.max(START);
        while has_room(start) && is_marked(start) {
            start += size;
        }
        let mut end = start;
        while has_room(end) && !is_marked(end) {
            end += size;
        }
        if start == end {
            return None;
        }
        if is_dirty {
            // SAFETY: the range is within the block and unused.
            unsafe { block.cast::<u8>().add(start).write_bytes(0, end - start) };
        }
        Some(start..end)
    }

    /// Forgets all marks.
    ///
    /// # Safety
    ///
    /// The block must be ready.
    pub(crate) unsafe fn clear_marks(block: NonNull<Self>) {
        // SAFETY: guaranteed by the caller.
        let block = unsafe { &mut *block.as_ptr() };
        block.marks = [0; WORDS];
        block.marked = 0;
        block.is_dirty = true;
    }

    /// Marks an object, and returns whether it was not marked before.
    ///
    /// # Safety
    ///
    /// The object must be in a block, and nothing else may access that at the same time.
    pub(crate) unsafe fn mark(object: NonNull<u8>) -> bool {
        let address = object.as_ptr().expose_provenance();
        let offset = address % BLOCK_SIZE;
        let block = std::ptr::with_exposed_provenance_mut::<Self>(address - offset);
        let (word, bit) = position(offset);
        // SAFETY: the block starts at the last multiple of its size.
        let block = unsafe { &mut *block };
        let is_new = block.marks[word] & bit == 0;
        block.marks[word] |= bit;
        block.marked += usize::from(is_new);
        is_new
    }
}
