//! The layout of managed objects in memory.
//!
//! Every object starts with a header of 8 bytes. Its low 32 bits are the index of the
//! type, which the compiler assigns. The others are reserved for the garbage
//! collector and zero for now.

/// The size of the header. The fields of an object follow it, laid out like those of
/// a C structure.
pub const HEADER: u64 = 8;

/// The offset of an array's length, an `int64_t`.
pub const ARRAY_LENGTH: u64 = 8;

/// The offset of an array's first element. The others follow without gaps.
pub const ARRAY_ELEMENTS: u64 = 16;
