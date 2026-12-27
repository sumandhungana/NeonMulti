//! What compiled code relies on, as `neon_abi::layout` describes it.

/// Describes a heap type.
#[derive(Debug)]
#[repr(C)]
pub struct HeapType {
    /// What kind of objects these are.
    pub kind: HeapTypeKind,
    /// How many fields are references.
    pub reference_count: u64,
    /// The offsets of these fields from the start of the object.
    pub references: *const u64,
}

/// A kind of heap type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(transparent)]
pub struct HeapTypeKind(u64);

impl HeapTypeKind {
    /// Objects with fields.
    pub const OBJECT: Self = Self(0);
    /// Arrays of anything but references.
    pub const VALUES: Self = Self(1);
    /// Arrays of references.
    pub const REFERENCES: Self = Self(2);
}

/// Set in the header of objects that are not on the heap.
pub(crate) const HEADER_CONSTANT: u64 = 1 << 32;

/// The offset of an array's length.
pub(crate) const ARRAY_LENGTH: usize = 8;

/// The offset of an array's first element.
pub(crate) const ARRAY_ELEMENTS: usize = 16;

/// How many references the stack for them has room for.
pub(crate) const ROOT_CAPACITY: usize = 1 << 21;

#[cfg(test)]
mod tests {
    use super::*;
    use neon_abi::layout;

    #[test]
    fn layout_matches_the_abi() {
        assert_eq!(HeapTypeKind::OBJECT.0, layout::KIND_OBJECT);
        assert_eq!(HeapTypeKind::VALUES.0, layout::KIND_VALUES);
        assert_eq!(HeapTypeKind::REFERENCES.0, layout::KIND_REFERENCES);
        assert_eq!(HEADER_CONSTANT, layout::HEADER_CONSTANT);
        assert_eq!(ARRAY_LENGTH as u64, layout::ARRAY_LENGTH);
        assert_eq!(ARRAY_ELEMENTS as u64, layout::ARRAY_ELEMENTS);
        assert_eq!(ROOT_CAPACITY, layout::ROOT_CAPACITY);
        assert_eq!(std::mem::offset_of!(HeapType, reference_count), 8);
        assert_eq!(std::mem::offset_of!(HeapType, references), 16);
        assert_eq!(size_of::<HeapType>(), 24);
        // The macro only accepts the names of the variables.
        assert_eq!(stringify!(neon_roots), layout::ROOTS);
        assert_eq!(stringify!(neon_root_top), layout::ROOT_TOP);
        assert_eq!(stringify!(neon_unused), layout::UNUSED);
        let _ = (
            &crate::neon_roots,
            &crate::neon_root_top,
            &crate::neon_unused,
        );
    }
}
