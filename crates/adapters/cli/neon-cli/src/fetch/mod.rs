//! `neon fetch` downloads the source code of the libraries that a `pom.xml` or a build file of
//! Gradle names.
//!
//! The archives go to `libs` next to it, where the Java frontend finds them. `neon.lock` keeps
//! their checksums, so everybody who works on a project gets the same files. Nothing that is
//! downloaded runs. See `docs/adr/0020-libraries-from-source.md`.

pub(crate) mod gradle;
pub(crate) mod pom;
mod repository;
mod sha256;
mod xml;

use std::collections::HashSet;
use std::fmt::Write as _;
use std::fs;
use std::io;
use std::path::Path;

use crate::archive::Archive;
use pom::Library;
use repository::{Coordinates, Repository};

pub(crate) const LOCK: &str = "neon.lock";
const FOLDER: &str = "libs";
const SOURCES: &str = "-sources.jar";

/// One line of the lock file.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Locked {
    checksum: String,
    library: String,
    file: String,
}

/// Fetches the libraries for a build file and returns what to tell the user.
pub(crate) fn fetch(pom: &Path) -> Result<String, String> {
    fetch_from(pom, &Repository::from_environment())
}

fn fetch_from(pom: &Path, repository: &Repository) -> Result<String, String> {
    let project = pom.parent().unwrap_or(Path::new(""));
    let lock = project.join(LOCK);
    let old = match fs::read_to_string(&lock) {
        Ok(text) => {
            parse_lock(&text).map_err(|problem| format!("{}: {problem}", lock.display()))?
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Vec::new(),
        Err(error) => return Err(format!("{}: {error}", lock.display())),
    };
    let libraries = if crate::project::is_gradle(pom) {
        gradle::libraries(pom, repository)?
    } else {
        pom::libraries(pom, repository)?
    };
    let folder = project.join(FOLDER);
    let mut report = String::new();
    let mut new = Vec::new();
    let mut downloaded = Vec::new();
    for (library, file) in libraries.iter().zip(file_names(&libraries)) {
        let name = library.coordinates.to_string();
        let expected = old.iter().find(|locked| locked.library == name);
        let path = folder.join(&file);
        let existing = read_existing(&path)?;
        let existing = existing.map(|bytes| sha256::checksum(&bytes));
        let checksum = match (existing, expected) {
            (Some(existing), Some(expected)) if existing == expected.checksum => existing,
            (existing, _) => {
                let Some(bytes) = repository.read(&library.coordinates, SOURCES)? else {
                    missing_sources(library, &mut report)?;
                    continue;
                };
                let checksum = sha256::checksum(&bytes);
                if expected.is_some_and(|expected| expected.checksum != checksum) {
                    return Err(format!(
                        "{name}: the download is not the file that `{LOCK}` has the checksum of; \
                         somebody may have changed it"
                    ));
                }
                match existing {
                    Some(existing) if existing != checksum => {
                        return Err(format!(
                            "{}: this is not the published file; remove it to download that",
                            path.display()
                        ));
                    }
                    Some(_) => {}
                    None => {
                        check_archive(&bytes, &name)?;
                        downloaded.push((path, bytes));
                    }
                }
                checksum
            }
        };
        let licenses = if library.licenses.is_empty() {
            "unknown license".to_owned()
        } else {
            library.licenses.join(", ")
        };
        let _ = writeln!(report, "{name} ({licenses})");
        new.push(Locked {
            checksum,
            library: name,
            file,
        });
    }

    // Nothing has changed until here.
    let describe = |path: &Path, error: io::Error| format!("{}: {error}", path.display());
    if !downloaded.is_empty() {
        fs::create_dir_all(&folder).map_err(|error| describe(&folder, error))?;
    }
    for (path, bytes) in &downloaded {
        write(path, bytes).map_err(|error| describe(path, error))?;
    }
    let mut removed = 0;
    for locked in old {
        let path = folder.join(&locked.file);
        // Other versions would hide the new ones. Files that somebody changed are left alone.
        if new.iter().all(|other| other.file != locked.file)
            && let Some(bytes) = read_existing(&path)?
        {
            if sha256::checksum(&bytes) == locked.checksum {
                fs::remove_file(&path).map_err(|error| describe(&path, error))?;
                removed += 1;
            } else {
                let _ = writeln!(
                    report,
                    "note: {} is not needed anymore, but was changed; it stays",
                    path.display()
                );
            }
        }
    }
    write(&lock, format_lock(&new).as_bytes()).map_err(|error| describe(&lock, error))?;
    let _ = writeln!(
        report,
        "{} in `{FOLDER}`: {} downloaded, {} already there, {removed} removed",
        if new.len() == 1 {
            "1 library".to_owned()
        } else {
            format!("{} libraries", new.len())
        },
        downloaded.len(),
        new.len() - downloaded.len(),
    );
    Ok(report)
}

fn read_existing(path: &Path) -> Result<Option<Vec<u8>>, String> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("{}: {error}", path.display())),
    }
}

/// Writes a file that never exists with only a part of its contents.
fn write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut temporary = path.as_os_str().to_owned();
    temporary.push(".part");
    fs::write(&temporary, bytes)?;
    fs::rename(&temporary, path)
}

/// Libraries without sources are only a problem if the program uses them. The project names some
/// itself, which it probably does use.
fn missing_sources(library: &Library, report: &mut String) -> Result<(), String> {
    let name = &library.coordinates;
    match &library.needed_by {
        None => Err(format!(
            "{name} has no sources in the repository, so it cannot be used"
        )),
        Some(other) => {
            let _ = writeln!(
                report,
                "note: {name}, which {other} needs, has no sources; left out"
            );
            Ok(())
        }
    }
}

fn check_archive(bytes: &[u8], name: &str) -> Result<(), String> {
    let archive = Archive::new(bytes.to_vec()).map_err(|problem| format!("{name}: {problem}"))?;
    if archive.has_file_with(".java") || !archive.has_file_with(".kt") {
        return Ok(());
    }
    Err(format!(
        "{name} is written in Kotlin, which is not supported"
    ))
}

/// The names of the files in `libs`. Libraries of different groups can have the same one.
fn file_names(libraries: &[Library]) -> Vec<String> {
    let short =
        |library: &Coordinates| format!("{}-{}{SOURCES}", library.artifact, library.version);
    let mut seen = HashSet::new();
    let mut repeated = HashSet::new();
    for library in libraries {
        // Not all systems tell upper case from lower case.
        let name = short(&library.coordinates).to_lowercase();
        if !seen.insert(name.clone()) {
            repeated.insert(name);
        }
    }
    let names = libraries.iter().map(|library| {
        let name = short(&library.coordinates);
        if repeated.contains(&name.to_lowercase()) {
            format!("{}.{name}", library.coordinates.group)
        } else {
            name
        }
    });
    names.collect()
}

fn format_lock(libraries: &[Locked]) -> String {
    let mut lines: Vec<String> = libraries
        .iter()
        .map(|locked| format!("{} {} {}\n", locked.checksum, locked.library, locked.file))
        .collect();
    lines.sort_unstable_by(|a, b| a[64..].cmp(&b[64..]));
    let head = "# The SHA-256 checksums of the libraries that `neon fetch` downloaded.\n\
                # Keep this file in version control.\n";
    head.to_owned() + &lines.concat()
}

fn parse_lock(text: &str) -> Result<Vec<Locked>, String> {
    let mut libraries = Vec::new();
    for (index, line) in text.lines().enumerate() {
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        let parts: Vec<&str> = line.split_whitespace().collect();
        // The names of files must not lead out of the folder, since old ones are removed.
        let is_name = |name: &str| {
            let is_usual = |c: char| c.is_ascii_alphanumeric() || "._-+".contains(c);
            name.ends_with(SOURCES) && !name.starts_with('.') && name.chars().all(is_usual)
        };
        let is_checksum =
            |text: &str| text.len() == 64 && text.bytes().all(|byte| byte.is_ascii_hexdigit());
        match parts[..] {
            [checksum, library, file] if is_checksum(checksum) && is_name(file) => {
                libraries.push(Locked {
                    checksum: checksum.to_lowercase(),
                    library: library.to_owned(),
                    file: file.to_owned(),
                });
            }
            _ => {
                return Err(format!(
                    "line {}: expected a checksum, a library and a file",
                    index + 1
                ));
            }
        }
    }
    Ok(libraries)
}

#[cfg(test)]
mod tests;
