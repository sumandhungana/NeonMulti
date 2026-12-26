//! The native ABI contract shared by compiled code, the NeonMulti runtime and
//! foreign modules.
//!
//! This crate sits at the bottom of the dependency graph: both compiler and
//! runtime crates may depend on it, and it depends on neither. Only the ABI
//! version is defined so far; data layouts and calling conventions arrive with
//! native code generation.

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_displays_as_major_dot_minor() {
        assert_eq!(AbiVersion { major: 2, minor: 7 }.to_string(), "2.7");
    }
}
