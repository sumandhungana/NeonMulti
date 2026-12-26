//! The native ABI contract shared by compiled code, the NeonMulti runtime and
//! foreign modules.
//!
//! This crate sits at the bottom of the dependency graph: both compiler and
//! runtime crates may depend on it, and it depends on neither.

pub mod layout;
pub mod runtime;

use std::fmt;

/// A version of the NeonMulti native ABI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AbiVersion {
    /// Incremented for incompatible changes.
    pub major: u16,
    /// Incremented for backward-compatible additions.
    pub minor: u16,
}

impl AbiVersion {
    /// The ABI version implemented by this source tree.
    pub const CURRENT: Self = Self { major: 0, minor: 1 };
}

impl fmt::Display for AbiVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}", self.major, self.minor)
    }
}

/// A type that can cross the native ABI, with the C type it corresponds to.
///
/// Narrower integers are widened by the caller, because C ABIs disagree about
/// who extends them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AbiType {
    /// `int32_t`
    I32,
    /// `int64_t`
    I64,
    /// `float`
    F32,
    /// `double`
    F64,
    /// `void *`
    Ptr,
    /// A reference to a managed object, or null. Arrays are laid out as described
    /// in [`layout`].
    Ref,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_displays_as_major_dot_minor() {
        assert_eq!(AbiVersion { major: 2, minor: 7 }.to_string(), "2.7");
    }
}
