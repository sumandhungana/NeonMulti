//! Objects with memory of their own.

use std::alloc::{Layout, alloc_zeroed, dealloc};
use std::ptr::NonNull;

use crate::ALIGNMENT;

/// What is in front of a large object.
#[repr(C, align(8))]
pub(crate) struct Large {
    /// The size of the object.
    pub(crate) size: usize,
    pub(crate) is_marked: bool,
}

const PREFIX: usize = size_of::<Large>();

fn layout(size: usize) -> Option<Layout> {
    Layout::from_size_align(size.checked_add(PREFIX)?, ALIGNMENT).ok()
}

impl Large {
    /// Requests memory for an object, which is filled with zeros.
    pub(crate) fn new(size: usize) -> Option<NonNull<Self>> {
        // SAFETY: the size is not zero.
        let large = NonNull::new(unsafe { alloc_zeroed(layout(size)?) })?.cast::<Self>();
        let is_marked = false;
        // SAFETY: the memory is new, aligned and large enough.
        unsafe { large.write(Self { size, is_marked }) };
        Some(large)
    }

    pub(crate) fn object(large: NonNull<Self>) -> NonNull<u8> {
        // SAFETY: the object follows in the same memory.
        unsafe { large.cast::<u8>().add(PREFIX) }
    }

    /// Returns what is in front of an object.
    ///
    /// # Safety
    ///
    /// It must be a large object.
    pub(crate) unsafe fn of(object: NonNull<u8>) -> NonNull<Self> {
        // SAFETY: guaranteed by the caller.
        unsafe { object.sub(PREFIX).cast() }
    }

    /// Returns the memory to the system.
    ///
    /// # Safety
    ///
    /// Neither `large` nor the object may be used afterwards.
    pub(crate) unsafe fn free(large: NonNull<Self>) {
        // SAFETY: the memory was requested with this layout.
        unsafe {
            if let Some(layout) = layout(large.as_ref().size) {
                dealloc(large.as_ptr().cast(), layout);
            }
        }
    }
}
