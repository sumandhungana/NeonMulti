//! Strongly typed identifiers.
//!
//! Every identifier is an index into a table owned by a module or function. It
//! is only meaningful together with the owner that issued it.

use std::fmt;

macro_rules! define_id {
    ($(#[$meta:meta])* $name:ident, $prefix:literal) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(u32);

        impl $name {
            /// Creates an identifier from a raw table index.
            ///
            /// The verifier reports identifiers that do not name an entry.
            #[must_use]
            pub const fn from_raw(index: u32) -> Self {
                Self(index)
            }

            /// Returns the raw table index.
            #[must_use]
            pub const fn as_u32(self) -> u32 {
                self.0
            }

            #[allow(dead_code, reason = "not every identifier is allocated from a table")]
            pub(crate) fn from_index(index: usize) -> Self {
                Self(u32::try_from(index).expect("NIR table exceeds u32::MAX entries"))
            }

            pub(crate) const fn index(self) -> usize {
                self.0 as usize
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, concat!($prefix, "{}"), self.0)
            }
        }
    };
}

define_id!(
    /// An SSA value within one function.
    ValueId,
    "%"
);
define_id!(
    /// A basic block within one function.
    BlockId,
    "bb"
);
define_id!(
    /// A function within one module.
    FunctionId,
    "@"
);
define_id!(
    /// A garbage-collected heap type within one module.
    HeapTypeId,
    "$"
);
define_id!(
    /// A field position within one object type.
    FieldIndex,
    "#"
);
define_id!(
    /// A block of constant bytes within one module.
    DataId,
    "&"
);
define_id!(
    /// A global variable within one module.
    GlobalId,
    "!"
);
define_id!(
    /// A source file recorded in a module's metadata.
    SourceFileId,
    "file"
);
