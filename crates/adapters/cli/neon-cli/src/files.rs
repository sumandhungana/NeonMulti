//! Source files on disk.

use std::fs;
use std::path::{Component, Path, PathBuf};

use neon_compiler::ports::{AdapterError, Files};

/// Reads the files that a program consists of.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Disk;

impl Files for Disk {
    fn read(&self, path: &Path) -> Result<String, AdapterError> {
        fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()).into())
    }

    fn list(&self, folder: &Path) -> Vec<String> {
        let folder = if folder.as_os_str().is_empty() {
            Path::new(".")
        } else {
            folder
        };
        let entries = fs::read_dir(folder).into_iter().flatten().flatten();
        entries
            .filter_map(|entry| entry.file_name().into_string().ok())
            .collect()
    }

    fn absolute(&self, path: &Path) -> PathBuf {
        // Not all systems resolve `..` when they only make a path absolute.
        let has_parent = path.components().any(|part| part == Component::ParentDir);
        let absolute = if has_parent {
            fs::canonicalize(path)
        } else {
            std::path::absolute(path)
        };
        absolute.unwrap_or_else(|_| path.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_are_listed() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR"));
        let names = Disk.list(folder);
        assert!(names.contains(&"Cargo.toml".to_owned()), "{names:?}");
        assert!(names.contains(&"src".to_owned()), "{names:?}");
        assert!(Disk.list(&folder.join("nothing")).is_empty());
        assert!(!Disk.list(Path::new("")).is_empty());
        assert!(Disk.read(&folder.join("Cargo.toml")).is_ok());
        assert!(Disk.read(&folder.join("nothing")).is_err());
        let path = Disk.absolute(Path::new("Main.java"));
        assert!(path.is_absolute() && path.parent().is_some_and(|folder| folder.is_dir()));
    }
}
