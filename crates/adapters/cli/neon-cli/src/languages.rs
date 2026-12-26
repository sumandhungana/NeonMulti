//! The source languages: the one place to register a frontend.

use std::fmt::Write as _;
use std::path::Path;

use neon_compiler::ports::{Frontend, Language};
use neon_frontend_java::Java;
use neon_frontend_nir::Nir;

/// Returns every frontend. To add a language, add its frontend here.
pub(crate) fn frontends() -> Vec<Box<dyn Frontend>> {
    vec![Box::new(Java), Box::new(Nir)]
}

/// Languages on the roadmap. Remove one when its frontend is registered.
const PLANNED: &[Language] = &[
    Language {
        name: "Rust",
        extensions: &["rs"],
    },
    Language {
        name: "Go",
        extensions: &["go"],
    },
    Language {
        name: "Python",
        extensions: &["py"],
    },
    Language {
        name: "JavaScript",
        extensions: &["js"],
    },
];

/// Explains that a language is planned, rather than calling it unknown.
pub(crate) fn check_planned(path: &Path) -> Result<(), String> {
    let extension = path.extension().and_then(|extension| extension.to_str());
    let planned = PLANNED.iter().find(|language| {
        extension.is_some_and(|extension| language.extensions.contains(&extension))
    });
    match planned {
        Some(language) => Err(format!(
            "{}: {} is planned but not supported yet",
            path.display(),
            language.name
        )),
        None => Ok(()),
    }
}

/// Lists all languages for the user.
pub(crate) fn overview() -> String {
    let mut text = String::new();
    let mut add = |language: Language, status: &str| {
        let extensions = format!(".{}", language.extensions.join(", ."));
        let _ = writeln!(text, "{:<12}{extensions:<8}{status}", language.name);
    };
    for frontend in frontends() {
        add(frontend.language(), "supported");
    }
    for &language in PLANNED {
        add(language, "planned");
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_extension_belongs_to_one_language() {
        let mut extensions: Vec<&str> = frontends()
            .iter()
            .map(|frontend| frontend.language())
            .chain(PLANNED.iter().copied())
            .flat_map(|language| language.extensions)
            .copied()
            .collect();
        let count = extensions.len();
        extensions.sort_unstable();
        extensions.dedup();
        assert_eq!(extensions.len(), count);
    }

    #[test]
    fn planned_languages_are_recognized() {
        let message = check_planned(Path::new("a.py")).unwrap_err();
        assert_eq!(message, "a.py: Python is planned but not supported yet");
        assert!(check_planned(Path::new("a.java")).is_ok());
    }
}
