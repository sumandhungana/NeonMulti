//! Finds and parses the files of a program.
//!
//! A program starts with one file. As with `java Main.java`, a class `a.b.C` that is not in it is
//! in the file `a/b/C.java`, below the folder that the package of the first file implies. Only
//! files are read whose class is mentioned: imported, or named by code. That is decided before
//! any name has its meaning, so a file can turn out not to be needed, but none is missing.
//!
//! Libraries that the program uses, its dependencies, are folders or archives in `libs`, next to
//! those of the packages. Each contains the packages of one library. The program comes first, then the
//! libraries in the order of their names.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use neon_compiler::ports::{FrontendError, Source};

use crate::ast::{self, Import};
use crate::bytecode;
use crate::error::{JavaError, LIBRARY_FILE, Position};
use crate::lexer::{self, Token, TokenKind};
use crate::parser::{self, Origin};

/// Shown as the source file of library code.
pub(crate) const LIBRARY_PATH: &str = "<neon>/java/lang.java";

/// The folder with the libraries that a program uses.
const DEPENDENCIES: &str = "libs";

/// Where projects for Maven and Gradle have the folders of their packages.
const SOURCES: &str = "src/main/java";

/// The files of a program, starting with the one that it is run with.
#[derive(Debug, Default)]
pub(crate) struct Files {
    pub(crate) parsed: Vec<ast::File>,
    /// The paths of all files that were read.
    pub(crate) paths: Vec<PathBuf>,
}

/// Why the files could not be read.
#[derive(Debug)]
pub(crate) enum LoadError {
    Java(JavaError),
    /// A file cannot be read.
    Unreadable(String),
}

impl From<JavaError> for LoadError {
    fn from(error: JavaError) -> Self {
        Self::Java(error)
    }
}

impl Files {
    /// The paths as text.
    pub(crate) fn names(&self) -> Vec<String> {
        let paths = self.paths.iter();
        paths
            .map(|path| path.to_string_lossy().into_owned())
            .collect()
    }

    /// Describes an error for the user, with the path of its file.
    pub(crate) fn describe(&self, error: LoadError) -> FrontendError {
        let error = match error {
            LoadError::Java(error) => error,
            LoadError::Unreadable(message) => return FrontendError::Invalid(message),
        };
        let file = match error.file {
            // In an archive, the class says more than the archive.
            0 if !self
                .paths
                .first()
                .is_some_and(|path| bytecode::is_class(path)) =>
            {
                None
            }
            LIBRARY_FILE => Some(LIBRARY_PATH.into()),
            number => self.paths.get(number as usize).cloned(),
        };
        let mut message = error.description();
        if let Some((file, line)) = error.needed_by
            && let Some(path) = self.paths.get(file as usize)
        {
            message += &format!(" (needed by {}:{line})", path.display());
        }
        FrontendError::At {
            file,
            line: error.line as usize,
            column: error.column as usize,
            message,
        }
    }

    /// Reads and parses the program that begins with a file.
    pub(crate) fn load(&mut self, source: &Source<'_>) -> Result<(), LoadError> {
        if bytecode::is_archive(source.path) {
            return self.load_archive(source);
        }
        let text = source.text();
        let text = text.map_err(|error| LoadError::Unreadable(error.to_string().trim().into()))?;
        let (file, mentioned) = self.parse(source.path, text, Origin::Program)?;
        let absolute = source.files.absolute(source.path);
        let root = root(source.path, &absolute, &file.package);
        let file_depth = file.package.len() + 1;
        self.parsed.push(file);
        let mut loader = Loader {
            source,
            roots: roots(source, root, &absolute, file_depth),
            folders: HashMap::new(),
            known: HashSet::new(),
        };
        loader.note_classes(&self.parsed[0]);
        let mut pending = vec![mentioned];
        let mut next = 0;
        while let Some(mentioned) = pending.get(next) {
            let wanted = loader.wanted(&self.parsed[next], mentioned)?;
            next += 1;
            for (package, class) in wanted {
                let key = (package, class);
                if loader.known.contains(&key) {
                    continue;
                }
                let (path, origin) = loader.path(&key.0, &key.1);
                let start = file_start(self.parsed.len());
                let result = match source.files.read_text(&path) {
                    Ok(text) => {
                        let result = self.parse(&path, &text, origin);
                        result.and_then(|(file, mentioned)| {
                            check_contents(&file, &key, start)?;
                            Ok((file, mentioned))
                        })
                    }
                    // Some old libraries are not in UTF-8.
                    Err(error) if origin == Origin::Dependency => {
                        self.paths.push(path);
                        start.unsupported(error.to_string())
                    }
                    Err(error) => return Err(LoadError::Unreadable(error.to_string())),
                };
                let (file, mentioned) = match result {
                    Err(error) if origin == Origin::Dependency => {
                        loader.known.insert(key.clone());
                        (unusable(key, error), Mentioned::default())
                    }
                    result => result?,
                };
                loader.note_classes(&file);
                self.parsed.push(file);
                pending.push(mentioned);
            }
        }
        Ok(())
    }

    /// Parses a file and also returns the names that it mentions.
    fn parse(
        &mut self,
        path: &Path,
        text: &str,
        origin: Origin,
    ) -> Result<(ast::File, Mentioned), JavaError> {
        let number = u32::try_from(self.paths.len()).unwrap_or(LIBRARY_FILE - 1);
        self.paths.push(path.to_owned());
        let tokens = lexer::tokenize(text, number)?;
        let mentioned = Mentioned::in_tokens(&tokens);
        Ok((parser::parse(tokens, origin)?, mentioned))
    }
}

/// Stands for a file of a dependency that cannot be used.
pub(crate) fn unusable((package, class): ClassName, error: JavaError) -> ast::File {
    ast::File {
        package,
        imports: Vec::new(),
        classes: Vec::new(),
        annotations: Vec::new(),
        is_dependency: true,
        failure: Some((class, error)),
        trace_name: None,
    }
}

/// The folders that contain those of all packages: that of the program, and those of its
/// dependencies. The absolute path of the first file is `depth` names below the former.
fn roots(
    source: &Source<'_>,
    root: Option<PathBuf>,
    absolute: &Path,
    depth: usize,
) -> Vec<PathBuf> {
    let Some(root) = root else {
        return Vec::new();
    };
    // In projects for Maven and Gradle, the libraries are next to `src`.
    let is_nested = absolute
        .ancestors()
        .nth(depth)
        .is_some_and(|root| root.ends_with(SOURCES));
    let project = if !is_nested {
        root.clone()
    } else if root.ends_with(SOURCES) {
        root.ancestors().nth(3).unwrap_or(&root).to_owned()
    } else {
        root.join("../../..")
    };
    let folder = project.join(DEPENDENCIES);
    let mut names = source.files.list(&folder);
    names.sort_unstable();
    let folders = names.into_iter().map(|name| folder.join(name));
    [root].into_iter().chain(folders).collect()
}

fn file_start(number: usize) -> Position {
    Position {
        file: u32::try_from(number).unwrap_or(0),
        line: 1,
        column: 1,
    }
}

/// Checks that a file has the class that its path promises.
fn check_contents(
    file: &ast::File,
    (package, class): &(Vec<String>, String),
    position: Position,
) -> Result<(), JavaError> {
    if file.package != *package {
        return position.semantic(if package.is_empty() {
            "this file must not have a package, because of the folder it is in".to_owned()
        } else {
            format!(
                "this file must be in the package `{}`, because of the folder it is in",
                package.join(".")
            )
        });
    }
    if file.classes.iter().any(|other| other.name == *class) {
        return Ok(());
    }
    position.semantic(format!("this file must have a class `{class}`"))
}

/// The folder that contains those of all packages. `None` if a file is not where its package
/// belongs. It can then only use itself, as with older versions of Java. `absolute` is the same
/// path with the names of all folders.
fn root(path: &Path, absolute: &Path, package: &[String]) -> Option<PathBuf> {
    let mut names = absolute.parent()?;
    let mut folder = path.parent()?.to_owned();
    for name in package.iter().rev() {
        if names.file_name()?.to_str()? != name {
            return None;
        }
        names = names.parent()?;
        // The folder is given by its name, or else relative to the current one.
        if folder.file_name().is_none() || !folder.pop() {
            folder.push("..");
        }
    }
    Some(folder)
}

/// Whether a file seems to have a method `static void main(String...)`.
pub(crate) fn has_main(text: &str) -> bool {
    let Ok(tokens) = lexer::tokenize(text, 0) else {
        return false;
    };
    tokens.windows(4).enumerate().any(|(index, window)| {
        let is_main = matches!(
            [0, 1, 2, 3].map(|index| &window[index].kind),
            [
                TokenKind::Keyword("void"),
                TokenKind::Identifier(name),
                TokenKind::Symbol("("),
                TokenKind::Identifier(_) | TokenKind::Keyword("final"),
            ] if name == "main"
        );
        let before = tokens[..index].iter().rev().map(|token| &token.kind);
        let mut modifiers = before.take_while(|kind| matches!(kind, TokenKind::Keyword(_)));
        is_main && modifiers.any(|kind| *kind == TokenKind::Keyword("static"))
    })
}

/// The names in a file that could mean classes.
#[derive(Debug, Default)]
struct Mentioned {
    /// Names, or several with dots between them, each once and in order.
    paths: Vec<Vec<String>>,
}

impl Mentioned {
    fn in_tokens(tokens: &[Token]) -> Self {
        let kind = |index: usize| tokens.get(index).map_or(&TokenKind::End, |t| &t.kind);
        let is_symbol =
            |index: usize, symbol| matches!(kind(index), TokenKind::Symbol(s) if *s == symbol);
        let mut paths = Vec::new();
        let mut seen = HashSet::new();
        let mut index = 0;
        while let TokenKind::Keyword("package" | "import") | TokenKind::Symbol(";") = kind(index) {
            while !is_symbol(index, ";") && *kind(index) != TokenKind::End {
                index += 1;
            }
            index += 1;
        }
        while index < tokens.len() {
            // Classes within a class hide others there.
            let end = class_end(index, tokens.len(), &is_symbol);
            let declared: HashSet<&str> = (index..end)
                .filter_map(|index| declared_class(kind(index), kind(index + 1), kind(index + 2)))
                .collect();
            while index < end {
                let start = index;
                let mut path = Vec::new();
                while let TokenKind::Identifier(name) = kind(index) {
                    path.push(name.clone());
                    index += 1;
                    if !is_symbol(index, ".")
                        || !matches!(kind(index + 1), TokenKind::Identifier(_))
                    {
                        break;
                    }
                    index += 1;
                }
                let Some(first) = path.first() else {
                    index += 1;
                    continue;
                };
                let before = start.checked_sub(1);
                let is_member = before.is_some_and(|before| is_symbol(before, "."));
                let is_new =
                    before.is_some_and(|before| *kind(before) == TokenKind::Keyword("new"));
                let is_call = path.len() == 1 && is_symbol(index, "(") && !is_new;
                if !is_member
                    && !is_call
                    && !declared.contains(&**first)
                    && seen.insert(path.clone())
                {
                    paths.push(path);
                }
            }
        }
        Self { paths }
    }
}

/// The index after the closing brace of the class that starts at `index`.
fn class_end(
    mut index: usize,
    count: usize,
    is_symbol: &impl Fn(usize, &'static str) -> bool,
) -> usize {
    let mut depth = 0_usize;
    while index < count {
        if is_symbol(index, "{") {
            depth += 1;
        } else if is_symbol(index, "}") {
            depth = depth.saturating_sub(1);
            if depth == 0 {
                return index + 1;
            }
        }
        index += 1;
    }
    count
}

/// The name of the class whose declaration begins with these tokens.
fn declared_class<'t>(
    first: &TokenKind,
    second: &'t TokenKind,
    third: &TokenKind,
) -> Option<&'t str> {
    let TokenKind::Identifier(name) = second else {
        return None;
    };
    let is_declaration = match first {
        TokenKind::Keyword("class" | "interface" | "enum") => true,
        TokenKind::Identifier(word) if word == "record" => {
            matches!(third, TokenKind::Symbol("(" | "<"))
        }
        _ => false,
    };
    is_declaration.then_some(name)
}

/// A package, and a class in it that is not nested.
type ClassName = (Vec<String>, String);

struct Loader<'a> {
    source: &'a Source<'a>,
    /// The program's folder and those of its dependencies, or nothing if it is not known.
    roots: Vec<PathBuf>,
    /// The names in each package that was listed, and the first root that has them.
    folders: HashMap<Vec<String>, HashMap<String, usize>>,
    /// The classes of all files so far.
    known: HashSet<ClassName>,
}

impl Loader<'_> {
    fn note_classes(&mut self, file: &ast::File) {
        let names = file.classes.iter().map(|class| class.name.clone());
        self.known
            .extend(names.map(|name| (file.package.clone(), name)));
    }

    fn path(&mut self, package: &[String], class: &str) -> (PathBuf, Origin) {
        let name = format!("{class}.java");
        let root = self.names(package).get(&name).copied().unwrap_or(0);
        let folder = self.roots.get(root).cloned().unwrap_or_default();
        let folder = package.iter().fold(folder, |path, name| path.join(name));
        let origin = if root == 0 {
            Origin::Program
        } else {
            Origin::Dependency
        };
        (folder.join(name), origin)
    }

    /// The names in the folders of a package. Not all systems tell upper case from lower case
    /// when they open files, so this decides what exists.
    fn names(&mut self, package: &[String]) -> &HashMap<String, usize> {
        if !self.folders.contains_key(package) {
            let exists = match package.split_last() {
                Some((name, outer)) => self.names(outer).contains_key(name),
                None => true,
            };
            let mut names = HashMap::new();
            for (number, root) in self.roots.iter().enumerate().filter(|_| exists) {
                let folder = package
                    .iter()
                    .fold(root.clone(), |path, name| path.join(name));
                for name in self.source.files.list(&folder) {
                    names.entry(name).or_insert(number);
                }
            }
            self.folders.insert(package.to_vec(), names);
        }
        &self.folders[package]
    }

    /// Whether a package has a class, in a file of its own unless it is known already.
    fn has_class(&mut self, package: &[String], class: &str) -> bool {
        self.known.contains(&(package.to_vec(), class.to_owned()))
            || self.names(package).contains_key(&format!("{class}.java"))
    }

    fn has_package(&mut self, package: &[String]) -> bool {
        self.known.iter().any(|(known, _)| known == package)
            || self.names(package).keys().any(|name| {
                let extension = Path::new(name).extension();
                extension.is_some_and(|extension| extension == "java")
            })
    }

    /// Finds the class that a name with its package begins with.
    fn class_in(&mut self, path: &[String]) -> Option<ClassName> {
        (1..path.len()).find_map(|count| {
            let (package, rest) = path.split_at(count);
            self.has_class(package, &rest[0])
                .then(|| (package.to_vec(), rest[0].clone()))
        })
    }

    /// Lists the classes that a file needs.
    fn wanted(
        &mut self,
        file: &ast::File,
        mentioned: &Mentioned,
    ) -> Result<Vec<ClassName>, JavaError> {
        let mut wanted = Vec::new();
        let mut packages = vec![&file.package];
        let mut imported = HashSet::new();
        for import in &file.imports {
            if !import.is_static && !import.is_for_all {
                imported.extend(import.path.last());
            }
            if is_in_library(&import.path) {
                continue;
            }
            match self.class_in(&import.path) {
                Some(class) => wanted.push(class),
                None if import.is_for_all
                    && !import.is_static
                    && self.has_package(&import.path) =>
                {
                    packages.push(&import.path);
                }
                // It only matters if the program uses it.
                None if file.is_dependency => {}
                None => return self.missing(import),
            }
        }
        for path in &mentioned.paths {
            let first = &path[0];
            if imported.contains(first) || is_in_library(path) {
                continue;
            }
            let mut found = false;
            for package in &packages {
                // Classes of the same package hide those of others.
                if !found && self.has_class(package, first) {
                    wanted.push((package.to_vec(), first.clone()));
                    found = *package == &file.package;
                }
            }
            if !found {
                wanted.extend(self.class_in(path));
            }
        }
        Ok(wanted)
    }

    fn missing<T>(&self, import: &Import) -> Result<T, JavaError> {
        let is_member = import.is_static && !import.is_for_all;
        let count = import.path.len() - usize::from(is_member);
        let name = import.path[..count].join(".");
        if ["javax", "jdk", "sun"].contains(&&*import.path[0]) {
            return import
                .position
                .unsupported(format!("`{name}` of the Java library"));
        }
        let what = if import.is_for_all && !import.is_static {
            "package or class"
        } else {
            "class"
        };
        // Archives without sources have the same names otherwise.
        let has_compiled = self.roots.iter().any(|root| {
            let name = root.to_string_lossy();
            name.ends_with(".jar") && !name.ends_with("-sources.jar")
        });
        let reason = if self.roots.is_empty() {
            "the first file is not in the folder of its package, so others cannot be found"
        } else if has_compiled {
            "no file of the program or in `libs` has it; libraries need the archive that ends \
             with `-sources.jar`"
        } else {
            "no file of the program or in `libs` has it"
        };
        import
            .position
            .semantic(format!("cannot find the {what} `{name}`: {reason}"))
    }
}

/// Whether a full name belongs to the library, which has its own files.
fn is_in_library(path: &[String]) -> bool {
    path.len() > 1 && path[0] == "java"
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mentioned(source: &str) -> Vec<String> {
        let tokens = lexer::tokenize(source, 0).unwrap();
        let paths = Mentioned::in_tokens(&tokens).paths;
        paths.iter().map(|path| path.join(".")).collect()
    }

    #[test]
    fn classes_are_mentioned_by_their_names() {
        let source = "package p; import q.R;; class T extends U<V> { x.y.Z f(W w) {
            g(); new H(); A.b(); this.c = d.e(); return I::new; } }";
        let expected = "T U V x.y.Z W w H A.b d.e I";
        // The class itself is known, but not mentioned.
        let expected: Vec<_> = expected.split(' ').skip(1).collect();
        assert_eq!(mentioned(source), expected);
    }

    #[test]
    fn nested_classes_hide_others() {
        let source = "class A { B b; class B {} record C(int i) {} C c; } class D { B b; C c; }";
        // `record` could also be a class. There is just no file for it.
        assert_eq!(mentioned(source), ["b", "record", "i", "c", "B", "C"]);
    }

    #[test]
    fn packages_imply_folders() {
        let root = |path, package: &[&str]| {
            let package: Vec<_> = package.iter().map(|&name| name.to_owned()).collect();
            super::root(Path::new(path), &Path::new("/x/y").join(path), &package)
        };
        assert_eq!(root("Main.java", &["y"]), Some("..".into()));
        assert_eq!(root("Main.java", &["x", "y"]), Some("../..".into()));
        assert_eq!(root("a/Main.java", &["y", "a"]), Some("..".into()));
        assert_eq!(root("Main.java", &[]), Some("".into()));
        assert_eq!(root("src/a/b/Main.java", &["a", "b"]), Some("src".into()));
        assert_eq!(root("a/Main.java", &["a"]), Some("".into()));
        assert_eq!(root("src/Main.java", &["a"]), None);
        assert_eq!(root("Main.java", &["a"]), None);
    }
}
