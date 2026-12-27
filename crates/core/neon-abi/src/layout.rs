//! The layout of managed objects in memory.
//!
//! Every object starts with a header of 8 bytes. Its low 32 bits are the index of the
//! type, which the compiler assigns. The others belong to the garbage collector, and only
//! [`HEADER_CONSTANT`] is used so far.

/// The size of the header. The fields of an object follow it, laid out like those of
/// a C structure.
pub const HEADER: u64 = 8;

/// The offset of an array's length, an `int64_t`.
pub const ARRAY_LENGTH: u64 = 8;

/// The offset of an array's first element. The others follow without gaps.
pub const ARRAY_ELEMENTS: u64 = 16;

/// Set in the header of objects that are part of the program instead of the heap. They never
/// change and refer to no others.
pub const HEADER_CONSTANT: u64 = 1 << 32;

// Compiled code describes each heap type to the garbage collector, ordered by their indices,
// and passes that to `runtime::START`. A description consists of its kind, an `int64_t`; how
// many fields are references, an `int64_t`; and the address of their offsets from the start of
// the object, which are `int64_t` as well.

/// The kind of heap types with fields.
pub const KIND_OBJECT: u64 = 0;

/// The kind of arrays of anything but references.
pub const KIND_VALUES: u64 = 1;

/// The kind of arrays of references.
pub const KIND_REFERENCES: u64 = 2;

/// How many references the stack for them has room for. Compiled code calls
/// `runtime::OVERFLOW` before there are fewer than [`ROOT_RESERVE`] left.
pub const ROOT_CAPACITY: usize = 1 << 21;

/// How many references the functions of the runtime can add to the stack at a time.
pub const ROOT_RESERVE: usize = 16;

/// The symbol of the stack of references, an array of [`ROOT_CAPACITY`] of them.
pub const ROOTS: &str = "neon_roots";

/// The symbol of a variable with the address of the first unused element of [`ROOTS`]. A
/// function that keeps references first fills elements from there on, then moves this up, and
/// moves it back before it returns.
pub const ROOT_TOP: &str = "neon_root_top";
