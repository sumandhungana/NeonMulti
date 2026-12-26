//! Module metadata and source locations.

use std::fmt;

use crate::SourceFileId;

/// A version of the NIR format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NirVersion {
    /// Incremented for incompatible changes.
    pub major: u16,
    /// Incremented for backward-compatible additions.
    pub minor: u16,
}

impl NirVersion {
    /// The version produced and understood by this crate.
    pub const CURRENT: Self = Self { major: 0, minor: 4 };

    /// Returns whether this crate understands modules of this version.
    #[must_use]
    pub const fn is_supported(self) -> bool {
        self.major == Self::CURRENT.major && self.minor <= Self::CURRENT.minor
    }
}

impl fmt::Display for NirVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}", self.major, self.minor)
    }
}

/// Information about a module that does not affect its execution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModuleMetadata {
    /// The NIR version the module was written against.
    pub version: NirVersion,
    /// The tool that produced the module. Purely informational: no compiler
    /// stage may change behavior based on it.
    pub producer: Option<String>,
    source_files: Vec<String>,
}

impl Default for ModuleMetadata {
    fn default() -> Self {
        Self {
            version: NirVersion::CURRENT,
            producer: None,
            source_files: Vec::new(),
        }
    }
}

impl ModuleMetadata {
    /// Records a source file so that locations can refer to it.
    ///
    /// # Panics
    ///
    /// Panics if there are more than `u32::MAX` files.
    pub fn add_source_file(&mut self, path: impl Into<String>) -> SourceFileId {
        let id = SourceFileId::from_index(self.source_files.len());
        self.source_files.push(path.into());
        id
    }

    /// Returns the path of a source file.
    #[must_use]
    pub fn source_file(&self, id: SourceFileId) -> Option<&str> {
        self.source_files.get(id.index()).map(String::as_str)
    }

    /// Returns all source file paths in identifier order.
    #[must_use]
    pub fn source_files(&self) -> &[String] {
        &self.source_files
    }
}

/// A position in a source file, used for diagnostics.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SourceLocation {
    /// The file, as recorded in [`ModuleMetadata`].
    pub file: SourceFileId,
    /// The line, starting at 1.
    pub line: u32,
    /// The column, starting at 1.
    pub column: u32,
}
