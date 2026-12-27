//! Managed arrays.

use std::ptr::NonNull;

/// The header, length and start of the elements of an array. Compiled code relies on
/// this layout, which `neon_abi::layout` describes.
#[repr(C)]
pub struct Array {
    header: i64,
    length: i64,
}

/// A reference to an array on the managed heap or in constant data, or null.
pub type Reference = Option<NonNull<Array>>;

/// The offset of the first element.
const ELEMENTS: usize = size_of::<Array>();

#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the lower half is the type"
)]
fn allocate(size: Option<usize>, header: i64) -> NonNull<u8> {
    let memory = size
        .ok_or(neon_gc::Error::OutOfMemory)
        // The upper half of a header belongs to the object that it comes from.
        .and_then(|size| neon_gc::allocate(size, header as u32));
    memory.unwrap_or_else(|error| crate::fail(&error.to_string()))
}

/// Implements `neon_abi::runtime::ALLOCATE_OBJECT`.
#[unsafe(no_mangle)]
pub extern "C" fn neon_allocate_object(size: i64, header: i64) -> Option<NonNull<u8>> {
    Some(allocate(usize::try_from(size).ok(), header))
}

/// Implements `neon_abi::runtime::ALLOCATE_ARRAY`.
#[unsafe(no_mangle)]
pub extern "C" fn neon_allocate_array(length: i64, element_size: i64, header: i64) -> Reference {
    let size = length
        .checked_mul(element_size)
        .and_then(|size| usize::try_from(size).ok())
        .and_then(|size| size.checked_add(ELEMENTS));
    let array = allocate(size, header).cast::<Array>();
    // SAFETY: the memory is large enough, aligned and not used by anything else.
    unsafe { (*array.as_ptr()).length = length };
    Some(array)
}

/// Returns whether there is memory for an array, and keeps it until the next object is created.
pub(crate) fn has_room(length: i32, element_size: i32) -> bool {
    let number = |number| usize::try_from(number).ok();
    let size = number(length).zip(number(element_size));
    let size = size.and_then(|(length, size)| length.checked_mul(size)?.checked_add(ELEMENTS));
    size.is_some_and(neon_gc::has_room)
}

/// Creates an array of references that are null, with the header of another array.
///
/// # Safety
///
/// `array` must refer to an array.
pub(crate) unsafe fn new_like(array: Reference, length: i32) -> Reference {
    // SAFETY: guaranteed by the caller.
    let header = unsafe { array?.as_ref().header };
    let size = i64::try_from(size_of::<Reference>()).unwrap_or(i64::MAX);
    neon_allocate_array(length.max(0).into(), size, header)
}

/// Changes an element of an array of references.
///
/// # Safety
///
/// `array` must be an array of references that has this element.
pub(crate) unsafe fn set_reference(array: NonNull<Array>, index: usize, element: Reference) {
    // SAFETY: guaranteed by the caller.
    unsafe {
        let elements = array.byte_add(ELEMENTS).cast::<Reference>();
        elements.add(index).write(element);
    }
}

/// Creates an array with the given header and elements, which must not contain padding.
pub(crate) fn from_slice<T: Copy>(header: i64, elements: &[T]) -> Reference {
    from_parts(header, [elements])
}

/// Creates an array from the elements of several slices, one after the other. They
/// must not contain padding.
pub(crate) fn from_parts<T: Copy, const N: usize>(header: i64, parts: [&[T]; N]) -> Reference {
    let length = parts.iter().map(|part| part.len()).sum::<usize>();
    let length = i64::try_from(length).unwrap_or(i64::MAX);
    let size = i64::try_from(size_of::<T>()).unwrap_or(i64::MAX);
    let array = neon_allocate_array(length, size, header)?;
    // SAFETY: the array was just created with room for exactly these elements.
    unsafe {
        let mut next = array.byte_add(ELEMENTS).cast::<T>();
        for part in parts {
            next.copy_from_nonoverlapping(NonNull::from(part).cast(), part.len());
            next = next.add(part.len());
        }
    }
    Some(array)
}

/// Views the elements of an array. A null reference has none.
///
/// # Safety
///
/// `array` must be null or refer to an array whose elements are of type `T`, and
/// they must not change for the duration of `'a`.
pub(crate) unsafe fn elements<'a, T: Copy>(array: Reference) -> &'a [T] {
    let Some(array) = array else {
        return &[];
    };
    // SAFETY: guaranteed by the caller.
    unsafe {
        let length = usize::try_from(array.as_ref().length).unwrap_or(0);
        std::slice::from_raw_parts(array.byte_add(ELEMENTS).cast::<T>().as_ptr(), length)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use neon_abi::layout;

    #[test]
    fn layout_matches_the_abi() {
        assert_eq!(
            std::mem::offset_of!(Array, length) as u64,
            layout::ARRAY_LENGTH
        );
        assert_eq!(ELEMENTS as u64, layout::ARRAY_ELEMENTS);
        assert_eq!(size_of::<Reference>(), size_of::<*const u8>());
    }

    #[test]
    fn arrays_keep_their_elements() {
        let array = from_slice(5, &[1_u16, 2, 3]);
        // SAFETY: the array was created with elements of this type.
        assert_eq!(unsafe { elements::<u16>(array) }, [1, 2, 3]);
        let joined = from_parts(5, [&[1_u8, 2][..], &[], &[3]]);
        // SAFETY: as above.
        assert_eq!(unsafe { elements::<u8>(joined) }, [1, 2, 3]);
        // SAFETY: null is allowed.
        assert!(unsafe { elements::<u16>(None) }.is_empty());
    }
}
