//! Finds the file that a project starts with, given only its folder or its build file.

use std::fs;
use std::path::{Path, PathBuf};

use neon_compiler::ports::{AdapterError, Frontend, NoFiles, Source};

use crate::fetch::{self, gradle, pom};

/// The files that describe a project, in the order in which they count.
const BUILD_FILES: [&str; 3] = ["pom.xml", "build.gradle", "build.gradle.kts"];

/// Where projects with a build file have the folders of their packages.
const SOURCES: &str = "src/main/java";

/// Folders within a project that contain no source code of its program.
const OTHER_FOLDERS: [&str; 7] = [
    "bin",
    "build",
    "libs",
    "node_modules",
    "out",
    "target",
    "test",
];

/// Libraries that find out about classes while they run, which needs reflection.
const FRAMEWORKS: [&str; 6] = [
    "org.springframework",
    "org.hibernate",
    "jakarta.",
    "javax.",
    "io.quarkus",
    "io.micronaut",
];

/// Whether a path names a build file of Gradle.
pub(crate) fn is_gradle(path: &Path) -> bool {
    is_named(path, &BUILD_FILES[1..])
}

fn is_named(path: &Path, names: &[&str]) -> bool {
    let name = path.file_name().and_then(|name| name.to_str());
    name.is_some_and(|name| names.contains(&name))
}

/// The folder of the project that a path names. `None` if it is a source file. The current folder
/// is empty, so that it does not show up in the paths of files.
fn folder(path: &Path) -> Option<&Path> {
    if is_named(path, &BUILD_FILES) {
        path.parent()
    } else if path == Path::new(".") {
        Some(Path::new(""))
    } else {
        path.is_dir().then_some(path)
    }
}

/// The build file of a project, unless `path` names a file already.
pub(crate) fn build_file(path: &Path) -> Result<PathBuf, String> {
    if is_named(path, &BUILD_FILES) || path.is_file() {
        return Ok(path.to_owned());
    }
    let folder = folder(path).unwrap_or(path);
    find_build_file(folder).ok_or_else(|| {
        format!(
            "{}: there is no {} here",
            path.display(),
            BUILD_FILES.join(", ")
        )
    })
}

fn find_build_file(folder: &Path) -> Option<PathBuf> {
    let mut files = BUILD_FILES.iter().map(|name| folder.join(name));
    files.find(|file| file.is_file())
}

/// The file that a program starts with: `path` itself, or the one with the main class if `path`
/// names a project.
pub(crate) fn main_file(path: &Path, frontends: &[Box<dyn Frontend>]) -> Result<PathBuf, String> {
    let Some(folder) = folder(path) else {
        return Ok(path.to_owned());
    };
    let build_file = if path.is_file() {
        Some(path.to_owned())
    } else {
        find_build_file(folder)
    };
    let sources = folder.join(SOURCES);
    // Without a build file, development environments use `src`.
    let simple = folder.join("src");
    let (root, is_whole_folder) = if sources.is_dir() {
        (sources, false)
    } else if build_file.is_none() && simple.is_dir() {
        (simple, false)
    } else {
        (folder.to_owned(), true)
    };
    if let Some(build_file) = &build_file {
        let class = if is_gradle(build_file) {
            gradle::Script::read(build_file)?.main_class()
        } else {
            pom::main_class(build_file)?
        };
        if let Some(class) = class {
            let file = root.join(class.replace('.', "/") + ".java");
            return if file.is_file() {
                Ok(file)
            } else {
                Err(format!(
                    "{}: the main class `{class}` is not at {}",
                    build_file.display(),
                    file.display()
                ))
            };
        }
    }
    let mut files = Vec::new();
    find_starts(&root, is_whole_folder, frontends, &mut files);
    files.sort();
    match &files[..] {
        [file] => Ok(file.clone()),
        [] => Err(format!(
            "{}: no Java class with a `main` method was found in this project",
            path.display()
        )),
        files => {
            let list = files.iter().map(|file| format!("\n  {}", file.display()));
            Err(format!(
                "{}: the project can start with several files; name one of them instead:{}",
                path.display(),
                list.collect::<String>()
            ))
        }
    }
}

/// Finds all files in a folder that a program can start with.
fn find_starts(
    folder: &Path,
    is_whole_folder: bool,
    frontends: &[Box<dyn Frontend>],
    files: &mut Vec<PathBuf>,
) {
    let current = if folder.as_os_str().is_empty() {
        Path::new(".")
    } else {
        folder
    };
    for entry in fs::read_dir(current).into_iter().flatten().flatten() {
        let (Ok(kind), Ok(name)) = (entry.file_type(), entry.file_name().into_string()) else {
            continue;
        };
        let path = folder.join(&name);
        // Links are not followed, since they can lead in a circle.
        if kind.is_dir() {
            let is_other = is_whole_folder && OTHER_FOLDERS.contains(&&*name);
            if !is_other && !name.starts_with('.') {
                find_starts(&path, is_whole_folder, frontends, files);
            }
            continue;
        }
        let extension = path.extension().and_then(|extension| extension.to_str());
        let frontend = extension.and_then(|extension| {
            let mut frontends = frontends.iter();
            frontends.find(|frontend| frontend.language().extensions.contains(&extension))
        });
        if let Some(frontend) = frontend
            && let Ok(text) = fs::read_to_string(&path)
            && frontend.can_start(&Source {
                path: &path,
                contents: text.as_bytes(),
                files: &NoFiles,
            })
        {
            files.push(path);
        }
    }
}

/// Adds to an error what is known about the libraries of the project, which can be the reason.
pub(crate) fn explain(path: &Path, error: AdapterError) -> AdapterError {
    let Some(folder) = folder(path) else {
        return error;
    };
    let build_file = if path.is_file() {
        Some(path.to_owned())
    } else {
        find_build_file(folder)
    };
    let Some(build_file) = build_file else {
        return error;
    };
    let names = if is_gradle(&build_file) {
        gradle::Script::read(&build_file).map(|script| script.library_names())
    } else {
        pom::library_names(&build_file)
    };
    let names = names.unwrap_or_default();
    let is_framework = |name: &&String| FRAMEWORKS.iter().any(|group| name.starts_with(group));
    if let Some(name) = names.iter().find(is_framework) {
        return format!(
            "{error}\nnote: the project uses {name}; frameworks that need reflection are not \
             supported"
        )
        .into();
    }
    let lock = fs::read_to_string(folder.join(fetch::LOCK)).unwrap_or_default();
    match names
        .iter()
        .find(|name| !lock.contains(&format!(" {name}:")))
    {
        Some(name) => {
            format!("{error}\nnote: the project uses {name}; `neon fetch` downloads libraries")
                .into()
        }
        None => error,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::languages;

    const MAIN: &str = "class A { public static void main(String[] args) { } }";

    /// A folder with files, which is removed at the end.
    struct Project(PathBuf);

    impl Drop for Project {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    impl Project {
        fn new(name: &str, files: &[(&str, &str)]) -> Self {
            let folder = format!("neon-project-{}-{name}", std::process::id());
            let project = Self(std::env::temp_dir().join(folder));
            for (path, text) in files {
                let path = project.0.join(path);
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(path, text).unwrap();
            }
            project
        }

        /// The result for a path in the project, with paths relative to it.
        fn main(&self, path: &str) -> Result<String, String> {
            let clean = |text: &str| {
                let text = text.replace(self.0.to_str().unwrap(), "P");
                text.replace('\\', "/")
            };
            let path = if path.is_empty() {
                self.0.clone()
            } else {
                self.0.join(path)
            };
            main_file(&path, &languages::frontends())
                .map(|file| clean(file.to_str().unwrap()))
                .map_err(|problem| clean(&problem))
        }
    }

    #[test]
    fn the_only_class_with_main_is_found() {
        let project = Project::new(
            "only",
            &[
                ("pom.xml", "<project/>"),
                ("src/main/java/a/build/A.java", MAIN),
                (
                    "src/main/java/a/B.java",
                    "class B { void main(String[] a) { } }",
                ),
                (
                    "src/main/java/a/C.java",
                    "class C { // static void main(String[] a)\n}",
                ),
                ("src/test/java/a/T.java", MAIN),
            ],
        );
        let expected = Ok("P/src/main/java/a/build/A.java".to_owned());
        assert_eq!(project.main(""), expected);
        assert_eq!(project.main("pom.xml"), expected);
        // A file stays as it is, even if there is none.
        assert_eq!(project.main("X.java"), Ok("P/X.java".to_owned()));
    }

    #[test]
    fn projects_without_a_build_file_work() {
        let project = Project::new("src", &[("src/A.java", MAIN), ("B.java", MAIN)]);
        assert_eq!(project.main(""), Ok("P/src/A.java".to_owned()));
        let project = Project::new("flat", &[("a/A.java", MAIN), ("target/B.java", MAIN)]);
        assert_eq!(project.main(""), Ok("P/a/A.java".to_owned()));
        let project = Project::new("none", &[("A.java", "class A { }")]);
        assert_eq!(
            project.main("").unwrap_err(),
            "P: no Java class with a `main` method was found in this project"
        );
    }

    #[test]
    fn build_files_decide_between_classes() {
        let files = [
            ("src/main/java/a/A.java", MAIN),
            ("src/main/java/a/B.java", MAIN),
        ];
        let with = |name, file, text| {
            let all: Vec<_> = files.iter().copied().chain([(file, text)]).collect();
            Project::new(name, &all)
        };
        let b = Ok("P/src/main/java/a/B.java".to_owned());
        let plugin = "<project><properties><p>a</p></properties><build><plugins><plugin>\
                      <configuration><mainClass>${p}.B</mainClass></configuration></plugin>\
                      </plugins></build></project>";
        assert_eq!(with("plugin", "pom.xml", plugin).main(""), b);
        let property =
            "<project><properties><exec.mainClass>a.B</exec.mainClass></properties></project>";
        assert_eq!(with("property", "pom.xml", property).main(""), b);
        let gradle = with(
            "gradle",
            "build.gradle",
            "application { mainClass = 'a.B' }",
        );
        assert_eq!(gradle.main(""), b);
        let missing = with("missing", "build.gradle.kts", "mainClass.set(\"a.C\")");
        assert_eq!(
            missing.main("").unwrap_err(),
            "P/build.gradle.kts: the main class `a.C` is not at P/src/main/java/a/C.java"
        );
        assert_eq!(
            with("several", "pom.xml", "<project/>")
                .main("")
                .unwrap_err(),
            "P: the project can start with several files; name one of them instead:\n  \
             P/src/main/java/a/A.java\n  P/src/main/java/a/B.java"
        );
    }

    #[test]
    fn errors_mention_missing_libraries() {
        let explain = |project: &Project| explain(&project.0, "e".into()).to_string();
        let gradle = "dependencies { api 'a:b:1'\napi 'a:c:1' }";
        let project = Project::new("libraries", &[("build.gradle", gradle)]);
        assert_eq!(
            explain(&project),
            "e\nnote: the project uses a:b; `neon fetch` downloads libraries"
        );
        let locked = [
            ("build.gradle", gradle),
            ("neon.lock", "x a:b:1 y\nx a:c:1 y"),
        ];
        assert_eq!(explain(&Project::new("locked", &locked)), "e");
        let pom = "<project><dependencies><dependency><groupId>org.springframework.boot</groupId>\
                   <artifactId>web</artifactId></dependency></dependencies></project>";
        assert_eq!(
            explain(&Project::new("spring", &[("pom.xml", pom)])),
            "e\nnote: the project uses org.springframework.boot:web; frameworks that need \
             reflection are not supported"
        );
    }

    #[test]
    fn build_files_are_found() {
        let project = Project::new("build", &[("build.gradle", ""), ("pom.xml", "")]);
        assert_eq!(build_file(&project.0), Ok(project.0.join("pom.xml")));
        let empty = Project::new("empty", &[("A.java", "")]);
        let message = build_file(&empty.0).unwrap_err();
        assert!(message.ends_with(": there is no pom.xml, build.gradle, build.gradle.kts here"));
    }
}
