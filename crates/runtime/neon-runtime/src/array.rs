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

/// Changes the first elements of an array of bytes, as many as it has.
///
/// # Safety
///
/// `array` must be null or an array of bytes that nothing else uses in the meantime.
pub(crate) unsafe fn write(array: Reference, bytes: &[u8]) {
    let Some(array) = array else {
        return;
    };
    // SAFETY: guaranteed by the caller. The length limits what is written.
    unsafe {
        let room = elements::<u8>(Some(array)).len();
        let target = array.byte_add(ELEMENTS).cast::<u8>().as_ptr();
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), target, bytes.len().min(room));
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

/// Views some bytes of an array.
///
/// # Safety
///
/// `array` must be an array of bytes that has these, or null if `length` is 0, and they must
/// not change for the duration of `'a`.
pub(crate) unsafe fn part<'a>(array: Reference, start: i64, length: i64) -> &'a [u8] {
    let range = usize::try_from(start)
        .ok()
        .zip(usize::try_from(length).ok());
    // SAFETY: guaranteed by the caller.
    let bytes = unsafe { elements::<u8>(array) };
    range
        .and_then(|(start, length)| bytes.get(start..start.checked_add(length)?))
        .unwrap_or_default()
}

/// Implements `neon_abi::runtime::COPY_ELEMENTS`.
///
/// # Safety
///
/// The arrays must have these elements, and be of the same type. They can be null if `count`
/// is 0.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn neon_copy_elements(
    target: Reference,
    target_start: i64,
    source: Reference,
    source_start: i64,
    count: i64,
    size: i64,
) {
    let (Some(target), Some(source)) = (target, source) else {
        return;
    };
    let bytes = |count: i64| usize::try_from(count.saturating_mul(size)).unwrap_or(0);
    // SAFETY: guaranteed by the caller. The memory may overlap.
    unsafe {
        let target = target
            .byte_add(ELEMENTS)
            .cast::<u8>()
            .add(bytes(target_start));
        let source = source
            .byte_add(ELEMENTS)
            .cast::<u8>()
            .add(bytes(source_start));
        source.copy_to(target, bytes(count));
    }
}

/// Implements `neon_abi::runtime::COMPARE_BYTES`.
///
/// # Safety
///
/// The arrays must be arrays of bytes that have these, or null if there are none.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn neon_compare_bytes(
    first: Reference,
    first_start: i64,
    first_length: i64,
    second: Reference,
    second_start: i64,
    second_length: i64,
) -> i32 {
    // SAFETY: guaranteed by the caller. Nothing changes the arrays in the meantime.
    let (first, second) = unsafe {
        (
            part(first, first_start, first_length),
            part(second, second_start, second_length),
        )
    };
    first.cmp(second) as i32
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

    #[test]
    fn elements_can_be_moved_within_an_array() {
        let array = from_slice(5, &[1_u16, 2, 3, 4, 5]);
        // SAFETY: all elements exist and have two bytes.
        unsafe {
            neon_copy_elements(array, 1, array, 0, 3, 2);
            assert_eq!(elements::<u16>(array), [1, 1, 2, 3, 5]);
            neon_copy_elements(array, 0, array, 2, 3, 2);
            assert_eq!(elements::<u16>(array), [2, 3, 5, 3, 5]);
            neon_copy_elements(None, 0, None, 0, 0, 2);
        }
    }

    #[test]
    fn bytes_are_compared_in_order() {
        let array = from_slice(5, b"abcab\xff");
        // SAFETY: all elements exist.
        let compare = |a, b, c, d| unsafe { neon_compare_bytes(array, a, b, array, c, d) };
        assert_eq!(compare(0, 2, 3, 2), 0);
        assert_eq!(compare(0, 2, 0, 3), -1);
        assert_eq!(compare(5, 1, 0, 3), 1);
        // SAFETY: null is allowed for no elements.
        assert_eq!(unsafe { neon_compare_bytes(None, 0, 0, array, 0, 1) }, -1);
    }
}
