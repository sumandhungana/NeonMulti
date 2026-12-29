//! Where libraries come from.

use std::fmt;
use std::fs;
use std::io;
use std::path::Path;
use std::process::Command;

/// The repository that Maven uses.
const CENTRAL: &str = "https://repo.maven.apache.org/maven2";

/// The names of a library and of its version.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct Coordinates {
    pub(crate) group: String,
    pub(crate) artifact: String,
    pub(crate) version: String,
}

impl fmt::Display for Coordinates {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}:{}", self.group, self.artifact, self.version)
    }
}

impl Coordinates {
    /// Checks names that become parts of addresses and paths. They come from the internet.
    pub(crate) fn check(&self) -> Result<(), String> {
        for name in [&self.group, &self.artifact, &self.version] {
            if name.contains("${") {
                return Err(format!("{self}: the value of `{name}` is not known"));
            }
        }
        if self.version.starts_with(['[', '(']) || self.version.contains(',') {
            return Err(format!("{self}: ranges of versions are not supported"));
        }
        if self.version.ends_with("-SNAPSHOT") || ["LATEST", "RELEASE"].contains(&&*self.version) {
            return Err(format!("{self}: only fixed versions are supported"));
        }
        for name in [&self.group, &self.artifact, &self.version] {
            let is_usual = |c: char| c.is_ascii_alphanumeric() || "._-+".contains(c);
            if name.is_empty()
                || name.starts_with('.')
                || name.contains("..")
                || !name.chars().all(is_usual)
            {
                return Err(format!("{self}: `{name}` is not a valid name"));
            }
        }
        Ok(())
    }

    /// The path of a file of this library in a repository, given how its name ends.
    fn path(&self, end: &str) -> String {
        let Self {
            group,
            artifact,
            version,
        } = self;
        let group = group.replace('.', "/");
        format!("{group}/{artifact}/{version}/{artifact}-{version}{end}")
    }
}

/// A repository on the internet, or a copy of one in a folder.
#[derive(Debug)]
pub(crate) struct Repository {
    location: String,
}

impl Repository {
    /// The one that the environment names, or Maven Central.
    pub(crate) fn from_environment() -> Self {
        let location = std::env::var("NEON_REPOSITORY").ok();
        let location = location.filter(|location| !location.is_empty());
        Self::new(location.as_deref().unwrap_or(CENTRAL))
    }

    pub(crate) fn new(location: &str) -> Self {
        Self {
            location: location.trim_end_matches('/').to_owned(),
        }
    }

    /// Reads a file of a library, given how its name ends. `None` if there is no such file.
    pub(crate) fn read(&self, library: &Coordinates, end: &str) -> Result<Option<Vec<u8>>, String> {
        library.check()?;
        let address = format!("{}/{}", self.location, library.path(end));
        if self.location.contains("://") {
            return download(&address);
        }
        match fs::read(Path::new(&address)) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(format!("{address}: {error}")),
        }
    }
}

/// Downloads a file with `curl`, which Windows and macOS come with. It checks the certificate.
fn download(address: &str) -> Result<Option<Vec<u8>>, String> {
    let output = Command::new("curl")
        .args(["--fail", "--silent", "--show-error", "--location"])
        // Also if the server names another address.
        .args(["--proto", "=https", "--proto-redir", "=https"])
        .args([
            "--retry",
            "2",
            "--connect-timeout",
            "20",
            "--max-time",
            "300",
        ])
        .args(["--max-filesize", "268435456", "--", address])
        .output()
        .map_err(|error| format!("cannot start `curl`, which downloads libraries: {error}"))?;
    if output.status.success() {
        return Ok(Some(output.stdout));
    }
    let message = String::from_utf8_lossy(&output.stderr);
    if output.status.code() == Some(22) && message.contains("error: 404") {
        return Ok(None);
    }
    Err(format!("{address}: {}", message.trim()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_must_not_lead_elsewhere() {
        let check = |group: &str, artifact: &str, version: &str| {
            let [group, artifact, version] = [group, artifact, version].map(str::to_owned);
            let library = Coordinates {
                group,
                artifact,
                version,
            };
            library.check().err()
        };
        assert_eq!(check("org.json", "json", "1.0-rc+1_2"), None);
        for (version, message) in [
            ("${v}", "a:b:${v}: the value of `${v}` is not known"),
            ("[1,2)", "a:b:[1,2): ranges of versions are not supported"),
            (
                "1-SNAPSHOT",
                "a:b:1-SNAPSHOT: only fixed versions are supported",
            ),
            ("LATEST", "a:b:LATEST: only fixed versions are supported"),
            ("..", "a:b:..: `..` is not a valid name"),
            ("1/2", "a:b:1/2: `1/2` is not a valid name"),
            ("1?x", "a:b:1?x: `1?x` is not a valid name"),
            ("", "a:b:: `` is not a valid name"),
        ] {
            assert_eq!(check("a", "b", version).as_deref(), Some(message));
        }
        for name in ["../x", "a\\b", "C:", ".hidden", "a..b", "é"] {
            assert!(check(name, "b", "1").is_some() && check("a", name, "1").is_some());
        }
        // `curl` only accepts addresses that are encrypted.
        let library = Coordinates {
            group: "a".into(),
            artifact: "b".into(),
            version: "1".into(),
        };
        let result = Repository::new("http://localhost:1/x/").read(&library, ".pom");
        assert!(
            result
                .unwrap_err()
                .starts_with("http://localhost:1/x/a/b/1/b-1.pom: ")
        );
    }
}
