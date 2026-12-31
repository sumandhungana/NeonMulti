//! Finds the class files that a program in an archive needs.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use neon_compiler::ports::Source;

use crate::error::{LIBRARY_FILE, Position};
use crate::files::{Files, LoadError, unusable};

use super::class_file::{ClassFile, Problem};
use super::declare::{declare, mentioned, split_name};

/// The version of Java whose code is used if an archive has some for several.
const JAVA_VERSION: u32 = 21;

/// Whether a path names an archive with a program.
pub(crate) fn is_archive(path: &Path) -> bool {
    path.extension().is_some_and(|extension| extension == "jar")
}

/// Whether a path names a class file.
pub(crate) fn is_class(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension == "class")
}

/// What an archive says about itself.
#[derive(Debug, Default, PartialEq, Eq)]
struct Manifest {
    main_class: Option<String>,
    has_versions: bool,
}

impl Manifest {
    fn new(text: &str) -> Self {
        // Long lines continue in the next one, after a space.
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        let text = text.replace("\n ", "");
        let mut manifest = Self::default();
        // What follows an empty line is about single files.
        for line in text.lines().take_while(|line| !line.is_empty()) {
            let Some((name, value)) = line.split_once(':') else {
                continue;
            };
            let value = value.trim();
            if name.eq_ignore_ascii_case("Main-Class") {
                manifest.main_class = Some(value.to_owned());
            } else if name.eq_ignore_ascii_case("Multi-Release") {
                manifest.has_versions = value.eq_ignore_ascii_case("true");
            }
        }
        manifest
    }
}

/// The folders in an archive that have classes, and what is in them.
struct Folders<'a> {
    source: &'a Source<'a>,
    /// Those that come first hide classes in others.
    roots: Vec<PathBuf>,
    names: HashMap<PathBuf, HashSet<String>>,
}

impl Folders<'_> {
    /// Finds the file of a class.
    fn find(&mut self, class: &str) -> Option<PathBuf> {
        let is_name =
            |name: &str| !matches!(name, "" | "." | "..") && !name.contains(['\\', ':', '\0']);
        if !class.split('/').all(is_name) {
            return None;
        }
        let (package, class) = split_name(class);
        let file = format!("{class}.class");
        self.roots.iter().find_map(|root| {
            let folder = package
                .iter()
                .fold(root.clone(), |path, name| path.join(name));
            let path = folder.join(&file);
            let files = self.source.files;
            let names = self
                .names
                .entry(folder)
                .or_insert_with_key(|folder| files.list(folder).into_iter().collect());
            names.contains(&file).then_some(path)
        })
    }
}

impl Files {
    /// Reads the classes that a program in an archive mentions, beginning with the one that the
    /// archive names.
    pub(crate) fn load_archive(&mut self, source: &Source<'_>) -> Result<(), LoadError> {
        let read = |path: &Path| {
            let bytes = source.files.read(path);
            bytes.map_err(|error| LoadError::Unreadable(error.to_string()))
        };
        let information = source.path.join("META-INF");
        let manifest = read(&information.join("MANIFEST.MF"))?;
        let manifest = Manifest::new(&String::from_utf8_lossy(&manifest));
        let Some(main_class) = manifest.main_class else {
            let message = "the archive does not say which class it starts with (`Main-Class`)";
            return Err(LoadError::Unreadable(message.to_owned()));
        };
        let mut roots = vec![source.path.to_owned()];
        if manifest.has_versions {
            let folder = information.join("versions");
            let names = source.files.list(&folder);
            let mut versions: Vec<u32> =
                names.iter().filter_map(|name| name.parse().ok()).collect();
            versions.retain(|&version| version <= JAVA_VERSION);
            versions.sort_unstable();
            for version in versions {
                roots.insert(0, folder.join(version.to_string()));
            }
        }
        let mut folders = Folders {
            source,
            roots,
            names: HashMap::new(),
        };

        let main_class = main_class.replace('.', "/");
        let Some(first) = folders.find(&main_class) else {
            let name = main_class.replace('/', ".");
            let message = format!("the archive does not have the class `{name}` it starts with");
            return Err(LoadError::Unreadable(message));
        };
        let mut known = HashSet::from([main_class.clone()]);
        let mut pending = vec![(main_class, first)];
        while let Some((name, path)) = pending.pop() {
            let number = self.paths.len();
            let start = Position {
                file: u32::try_from(number).unwrap_or(LIBRARY_FILE - 1),
                line: 1,
                column: 1,
            };
            let bytes = read(&path)?;
            self.paths.push(path);
            let at = |problem: Problem| problem.at(start);
            let class = ClassFile::read(&bytes).map_err(at).and_then(|class| {
                if class.name != name {
                    return Err(at(Problem::Damaged("it has another name than its class")));
                }
                Ok((mentioned(&class).map_err(at)?, declare(class, start)?))
            });
            let (names, file) = match class {
                Ok(class) => class,
                Err(error) if number == 0 => return Err(error.into()),
                Err(error) => (Vec::new(), unusable(split_name(&name), error)),
            };
            self.parsed.push(file);
            for name in names {
                // The library has its own classes.
                if !name.starts_with("java/")
                    && !known.contains(&name)
                    && let Some(path) = folders.find(&name)
                {
                    known.insert(name.clone());
                    pending.push((name, path));
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifests_can_have_long_lines_and_sections() {
        let manifest = Manifest::new(
            "Manifest-Version: 1.0\r\nmain-class: com.exam\r\n ple.Main \r\nMulti-Release: true\r\n\
             \r\nName: x\r\nMain-Class: Other\r\n",
        );
        let expected = Manifest {
            main_class: Some("com.example.Main".to_owned()),
            has_versions: true,
        };
        assert_eq!(manifest, expected);
        assert_eq!(Manifest::new(""), Manifest::default());
    }
}
