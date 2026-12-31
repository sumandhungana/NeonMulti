//! Source files on disk, and in archives there.

use std::collections::HashMap;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use neon_compiler::ports::{AdapterError, Files};

use crate::archive::Archive;

/// Reads the files that a program consists of. Archives whose names end with `.jar` or `.zip` are
/// like folders.
#[derive(Debug, Default)]
pub(crate) struct Disk {
    /// The archives that were read. Those that cannot be are missing, with the reason.
    archives: Mutex<HashMap<PathBuf, Result<Arc<Archive>, String>>>,
}

impl Disk {
    /// Finds the archive that a path leads into, and the rest of the path with `/`.
    fn archive(&self, path: &Path) -> Option<(Result<Arc<Archive>, String>, String)> {
        let is_archive = |path: &&Path| {
            let extension = path.extension().and_then(|extension| extension.to_str());
            matches!(extension, Some("jar" | "zip")) && path.is_file()
        };
        let archive = path.ancestors().find(is_archive)?;
        let rest = path.strip_prefix(archive).ok()?;
        let rest: Option<Vec<&str>> = rest.iter().map(|name| name.to_str()).collect();
        // Nothing here can panic and leave the map in a wrong state.
        let mut archives = self.archives.lock().unwrap_or_else(PoisonError::into_inner);
        let known = archives.entry(archive.to_owned()).or_insert_with(|| {
            let describe = |problem: String| format!("{}: {problem}", archive.display());
            let bytes = fs::read(archive).map_err(|error| describe(error.to_string()))?;
            let archive = Archive::new(bytes).map_err(|problem| describe(problem.to_owned()))?;
            Ok(Arc::new(archive))
        });
        Some((known.clone(), rest?.join("/")))
    }
}

impl Files for Disk {
    fn read(&self, path: &Path) -> Result<Vec<u8>, AdapterError> {
        let describe = |problem: &str| format!("{}: {problem}", path.display());
        let Some((archive, name)) = self.archive(path) else {
            return fs::read(path).map_err(|error| describe(&error.to_string()).into());
        };
        archive?
            .read(&name)
            .map_err(|problem| describe(problem).into())
    }

    fn list(&self, folder: &Path) -> Vec<String> {
        if let Some((archive, name)) = self.archive(folder) {
            return archive.map_or_else(|_| Vec::new(), |archive| archive.list(&name));
        }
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
        let disk = Disk::default();
        let folder = Path::new(env!("CARGO_MANIFEST_DIR"));
        let names = disk.list(folder);
        assert!(names.contains(&"Cargo.toml".to_owned()), "{names:?}");
        assert!(names.contains(&"src".to_owned()), "{names:?}");
        assert!(disk.list(&folder.join("nothing")).is_empty());
        assert!(!disk.list(Path::new("")).is_empty());
        assert!(disk.read(&folder.join("Cargo.toml")).is_ok());
        assert!(disk.read(&folder.join("nothing")).is_err());
        let path = disk.absolute(Path::new("Main.java"));
        assert!(path.is_absolute() && path.parent().is_some_and(|folder| folder.is_dir()));
    }

    #[test]
    fn archives_are_folders() {
        let folder = std::env::temp_dir().join(format!("neon-archive-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let archive = |name: &str, bytes: &[u8]| {
            let path = folder.join(name);
            fs::write(&path, bytes).unwrap();
            path
        };
        let files: [(&str, u16, &[u8], &[u8]); 2] = [
            ("a/B.java", 0, b"class B", b"class B"),
            ("C", 0, b"\xff", b"\xff"),
        ];
        let jar = archive("x-1.0.jar", &crate::archive::tests::archive(&files));
        let damaged = archive("damaged.jar", b"PK");
        let disk = Disk::default();
        assert_eq!(disk.list(&jar), ["C", "a"]);
        assert_eq!(disk.list(&jar.join("a")), ["B.java"]);
        assert_eq!(
            disk.read(&jar.join("a").join("B.java")).unwrap(),
            b"class B"
        );
        assert_eq!(disk.read(&jar.join("C")).unwrap(), b"\xff");
        let message = |path: PathBuf| disk.read_text(&path).unwrap_err().to_string();
        assert!(message(jar.join("C")).ends_with("C: the file is not in UTF-8"));
        assert!(message(damaged.join("C")).ends_with("damaged.jar: the archive is damaged"));
        assert!(disk.list(&damaged).is_empty());
        drop(disk);
        fs::remove_dir_all(&folder).unwrap();
    }
}
