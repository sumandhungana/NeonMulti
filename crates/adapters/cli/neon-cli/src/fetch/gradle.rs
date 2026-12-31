//! What a `build.gradle` or `build.gradle.kts` says about a project.
//!
//! These files are programs, and nothing here runs them. This reads the usual way to write down
//! libraries and the main class. Anything else about libraries is an error that names its line,
//! so that none is left out silently.

use std::cmp::Ordering;
use std::collections::HashMap;
use std::fs;
use std::path::Path;

use super::pom::{Dependency, Library, Model, Reader};
use super::repository::Repository;

/// Configurations whose libraries belong to the program.
const CONFIGURATIONS: [&str; 9] = [
    "api",
    "compile",
    "compileOnly",
    "compileOnlyApi",
    "implementation",
    "providedCompile",
    "providedRuntime",
    "runtime",
    "runtimeOnly",
];

/// The most variables that are replaced in one text, since they could contain each other.
const MAXIMUM_REPLACEMENTS: usize = 100;

#[derive(Debug, Clone, PartialEq, Eq)]
enum TokenKind {
    /// Names with dots between them.
    Word(String),
    /// A string, and whether `$` has a meaning in it.
    Text(String, bool),
    Symbol(char),
}

#[derive(Debug, Clone)]
struct Token {
    kind: TokenKind,
    line: usize,
}

/// A build file that was read.
#[derive(Debug, Default)]
pub(crate) struct Script {
    tokens: Vec<Token>,
    /// Variables with a fixed value. `None` if there are several.
    variables: HashMap<String, Option<(String, bool)>>,
}

/// The libraries that a script names.
#[derive(Debug, Default)]
struct Declared {
    libraries: Vec<Dependency>,
    platforms: Vec<Dependency>,
}

/// Finds all libraries that a project needs, given the path of its build file.
pub(crate) fn libraries(path: &Path, repository: &Repository) -> Result<Vec<Library>, String> {
    let declared = Script::read(path)?
        .declared()
        .map_err(|problem| format!("{}:{problem}", path.display()))?;
    let mut reader = Reader::new(repository);
    let mut project = Model {
        dependencies: declared.libraries,
        ..Model::default()
    };
    for platform in declared.platforms {
        let model = reader.model(&platform.coordinates(), 0)?;
        project.managed.extend(model.managed.iter().cloned());
    }
    reader.newest_libraries(&project)
}

impl Script {
    /// Reads a script and the `gradle.properties` next to it.
    pub(crate) fn read(path: &Path) -> Result<Self, String> {
        let text =
            fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
        let properties = fs::read_to_string(path.with_file_name("gradle.properties"));
        Self::new(&text, &properties.unwrap_or_default())
            .map_err(|problem| format!("{}:{problem}", path.display()))
    }

    fn new(text: &str, properties: &str) -> Result<Self, String> {
        let tokens = tokenize(text)?;
        let mut variables: HashMap<String, Option<(String, bool)>> = HashMap::new();
        for (index, token) in tokens.iter().enumerate() {
            let TokenKind::Text(value, is_template) = &token.kind else {
                continue;
            };
            let before = |count: usize| {
                let index = index.checked_sub(count)?;
                tokens.get(index).map(|token| &token.kind)
            };
            let is = |count, symbol| before(count) == Some(&TokenKind::Symbol(symbol));
            let name = match (before(1), before(2)) {
                // `name = "value"`
                (Some(TokenKind::Symbol('=')), Some(TokenKind::Word(name))) => last_name(name),
                // `extra["name"] = "value"`
                (Some(TokenKind::Symbol('=')), Some(TokenKind::Symbol(']'))) if is(4, '[') => {
                    match before(3) {
                        Some(TokenKind::Text(name, _)) => name,
                        _ => continue,
                    }
                }
                // `set("name", "value")`
                (Some(TokenKind::Symbol(',')), Some(TokenKind::Text(name, _)))
                    if is(3, '(')
                        && matches!(before(4), Some(TokenKind::Word(word)) if last_name(word) == "set") =>
                {
                    name
                }
                _ => continue,
            };
            let value = Some((value.clone(), *is_template));
            variables
                .entry(name.to_owned())
                .and_modify(|known| {
                    if *known != value {
                        *known = None;
                    }
                })
                .or_insert(value);
        }
        for line in properties.lines() {
            let line = line.trim();
            if let Some((name, value)) = line.split_once('=')
                && !line.starts_with(['#', '!'])
            {
                let value = Some((value.trim().to_owned(), false));
                variables.entry(name.trim().to_owned()).or_insert(value);
            }
        }
        Ok(Self { tokens, variables })
    }

    /// The class that the program starts with, if the script names it.
    pub(crate) fn main_class(&self) -> Option<String> {
        self.tokens.iter().enumerate().find_map(|(index, token)| {
            let is_name = match &token.kind {
                TokenKind::Word(word) => {
                    let word = word.strip_suffix(".set").unwrap_or(word);
                    ["mainClass", "mainClassName"].contains(&last_name(word))
                }
                TokenKind::Text(text, _) => text == "Main-Class",
                TokenKind::Symbol(_) => false,
            };
            if !is_name {
                return None;
            }
            // `=`, `(`, `:`, `to` or `] =` is between them.
            let after = self.tokens[index + 1..].iter().take(3);
            let value = after
                .take_while(|other| other.line == token.line)
                .find_map(|other| match &other.kind {
                    TokenKind::Text(text, is_template) => Some((text, *is_template)),
                    _ => None,
                });
            let (text, is_template) = value?;
            self.replace(text, is_template, token.line).ok()
        })
    }

    /// The names of the libraries as `group:artifact`, as far as they can be read.
    pub(crate) fn library_names(&self) -> Vec<String> {
        let declared = self.declared().unwrap_or_default();
        let names = declared.libraries.iter();
        names
            .map(|library| format!("{}:{}", library.group, library.artifact))
            .collect()
    }

    /// Replaces variables such as `$name` and `${name}`.
    fn replace(&self, text: &str, is_template: bool, line: usize) -> Result<String, String> {
        self.replace_some(text, is_template, line, &mut MAXIMUM_REPLACEMENTS.clone())
    }

    fn replace_some(
        &self,
        text: &str,
        is_template: bool,
        line: usize,
        left: &mut usize,
    ) -> Result<String, String> {
        if !is_template {
            return Ok(text.to_owned());
        }
        let mut result = String::new();
        let mut rest = text;
        while let Some((before, after)) = rest.split_once('$') {
            result += before;
            let (name, after) = match after.strip_prefix('{') {
                Some(after) => after
                    .split_once('}')
                    .ok_or_else(|| format!("{line}: a `}}` is missing"))?,
                None => {
                    let is_name = |c: char| c.is_alphanumeric() || c == '_';
                    let end = after.find(|c| !is_name(c)).unwrap_or(after.len());
                    after.split_at(end)
                }
            };
            let value = self.variables.get(last_name(name.trim()));
            let Some(Some((value, is_template))) = value else {
                return Err(format!("{line}: the value of `{name}` is not known"));
            };
            if *left == 0 {
                return Err(format!("{line}: `{name}` contains itself"));
            }
            *left -= 1;
            result += &self.replace_some(value, *is_template, line, left)?;
            rest = after;
        }
        Ok(result + rest)
    }

    /// Reads all blocks `dependencies` that are about the program. Those in `buildscript` are
    /// about the build.
    fn declared(&self) -> Result<Declared, String> {
        let mut declared = Declared::default();
        let mut index = 0;
        while index < self.tokens.len() {
            let is_block = self.symbol(index + 1) == Some('{');
            match self.word(index) {
                Some("dependencies") if is_block => {
                    index = self.dependencies(index + 2, &mut declared)?;
                }
                // Its contents are like those of the file.
                Some("allprojects") if is_block => index += 2,
                _ if self.symbol(index) == Some('{') => index = self.after_group(index),
                _ => index += 1,
            }
        }
        Ok(declared)
    }

    fn word(&self, index: usize) -> Option<&str> {
        match &self.tokens.get(index)?.kind {
            TokenKind::Word(word) => Some(word),
            _ => None,
        }
    }

    fn symbol(&self, index: usize) -> Option<char> {
        match self.tokens.get(index)?.kind {
            TokenKind::Symbol(symbol) => Some(symbol),
            _ => None,
        }
    }

    /// The index after the bracket that closes the one at `index`.
    fn after_group(&self, mut index: usize) -> usize {
        let mut depth = 0_usize;
        while index < self.tokens.len() {
            match self.symbol(index) {
                Some('{' | '(' | '[') => depth += 1,
                Some('}' | ')' | ']') => depth = depth.saturating_sub(1),
                _ => {}
            }
            index += 1;
            if depth == 0 {
                break;
            }
        }
        index
    }

    /// The index after the statement at `index`, which ends with its line.
    fn after_statement(&self, mut index: usize) -> usize {
        let mut line = self.tokens.get(index).map_or(0, |token| token.line);
        while let Some(token) = self.tokens.get(index) {
            if token.line != line || matches!(self.symbol(index), Some('}' | ';')) {
                break;
            }
            index = self.after_group(index);
            line = self.tokens[index - 1].line;
        }
        index
    }

    /// Reads the statements of a block and returns the index after it.
    fn dependencies(&self, mut index: usize, declared: &mut Declared) -> Result<usize, String> {
        while let Some(token) = self.tokens.get(index) {
            let line = token.line;
            match self.symbol(index) {
                Some('}') => return Ok(index + 1),
                Some(';') => {
                    index += 1;
                    continue;
                }
                _ => {}
            }
            let Some(name) = self.word(index) else {
                return Err(format!("{line}: expected the name of a configuration"));
            };
            let is_other = name.starts_with("test")
                || name.ends_with("AnnotationProcessor")
                || ["annotationProcessor", "developmentOnly"].contains(&name)
                || ["def", "val"].contains(&name);
            if is_other {
                index = self.after_statement(index);
            } else if CONFIGURATIONS.contains(&name) {
                index = self.configuration(index + 1, line, declared)?;
            } else {
                return Err(format!(
                    "{line}: `{name}` in `dependencies` is not supported"
                ));
            }
        }
        Ok(index)
    }

    /// Reads the libraries after the name of a configuration.
    fn configuration(
        &self,
        mut index: usize,
        line: usize,
        declared: &mut Declared,
    ) -> Result<usize, String> {
        let has_parentheses = self.symbol(index) == Some('(');
        index += usize::from(has_parentheses);
        let start = declared.libraries.len();
        if self.is_named_value(index) {
            let mut library = Dependency::default();
            while self.is_named_value(index) {
                let (name, value) = self.named_value(index, line)?;
                match name {
                    "group" => library.group = value,
                    "name" => library.artifact = value,
                    "version" => library.version = Some(value),
                    "classifier" => library.classifier = Some(value),
                    _ => return Err(format!("{line}: `{name}` is not supported here")),
                }
                index += 3;
                if self.symbol(index) == Some(',') {
                    index += 1;
                }
            }
            check(&library, line)?;
            declared.libraries.push(library);
        } else {
            loop {
                let is_platform = self.word(index) == Some("platform");
                if is_platform && self.symbol(index + 1) == Some('(') {
                    index += 2;
                }
                let Some(Token {
                    kind: TokenKind::Text(text, is_template),
                    ..
                }) = self.tokens.get(index)
                else {
                    return Err(self.unknown_library(index, line));
                };
                let library = library(&self.replace(text, *is_template, line)?, line)?;
                index += 1;
                if is_platform {
                    if self.symbol(index) == Some(')') {
                        index += 1;
                    }
                    declared.platforms.push(library);
                } else {
                    declared.libraries.push(library);
                }
                if self.symbol(index) != Some(',') {
                    break;
                }
                index += 1;
            }
        }
        if has_parentheses {
            if self.symbol(index) != Some(')') {
                return Err(format!("{line}: this library is written in an unknown way"));
            }
            index += 1;
        }
        if self.symbol(index) == Some('{') {
            index = self.options(index + 1, &mut declared.libraries[start..])?;
        }
        let ends = self
            .tokens
            .get(index)
            .is_none_or(|token| token.line != self.tokens[index - 1].line)
            || matches!(self.symbol(index), Some('}' | ';'));
        if ends {
            Ok(index)
        } else {
            Err(format!("{line}: this library is written in an unknown way"))
        }
    }

    /// Explains why there is no library at `index`.
    fn unknown_library(&self, index: usize, line: usize) -> String {
        let word = self.word(index).unwrap_or_default();
        match word {
            "project" => {
                format!("{line}: projects that use another project are not supported yet")
            }
            "files" | "fileTree" => format!(
                "{line}: `{word}` is not supported; put the source code of the library into `libs`"
            ),
            _ if word.starts_with("libs.") => format!(
                "{line}: version catalogs are not supported yet; write `{word}` as \
                 \"group:name:version\""
            ),
            _ => format!("{line}: this library is written in an unknown way"),
        }
    }

    /// Whether `name: "value"` or `name = "value"` is at `index`.
    fn is_named_value(&self, index: usize) -> bool {
        self.word(index).is_some()
            && matches!(self.symbol(index + 1), Some(':' | '='))
            && matches!(
                self.tokens.get(index + 2),
                Some(Token {
                    kind: TokenKind::Text(..) | TokenKind::Word(_),
                    ..
                })
            )
    }

    fn named_value(&self, index: usize, line: usize) -> Result<(&str, String), String> {
        let name = self.word(index).unwrap_or_default();
        let value = match &self.tokens[index + 2].kind {
            TokenKind::Text(text, is_template) => self.replace(text, *is_template, line)?,
            // A variable.
            TokenKind::Word(word) => self.replace(&format!("${{{word}}}"), true, line)?,
            TokenKind::Symbol(_) => String::new(),
        };
        Ok((name, value))
    }

    /// Reads the block after a library and returns the index after it.
    fn options(&self, mut index: usize, libraries: &mut [Dependency]) -> Result<usize, String> {
        while let Some(token) = self.tokens.get(index) {
            let line = token.line;
            if self.symbol(index) == Some('}') {
                return Ok(index + 1);
            }
            let exclusion = match self.word(index) {
                Some("because") => {
                    index = self.after_statement(index);
                    continue;
                }
                Some("transitive" | "isTransitive")
                    if self.symbol(index + 1) == Some('=')
                        && self.word(index + 2) == Some("false") =>
                {
                    index += 3;
                    ("*".to_owned(), "*".to_owned())
                }
                Some("exclude") => {
                    index += 1;
                    let has_parentheses = self.symbol(index) == Some('(');
                    index += usize::from(has_parentheses);
                    let mut exclusion = ("*".to_owned(), "*".to_owned());
                    let start = index;
                    while self.is_named_value(index) {
                        let (name, value) = self.named_value(index, line)?;
                        match name {
                            "group" => exclusion.0 = value,
                            "module" => exclusion.1 = value,
                            _ => return Err(format!("{line}: `{name}` is not supported here")),
                        }
                        index += 3;
                        if self.symbol(index) == Some(',') {
                            index += 1;
                        }
                    }
                    if index == start {
                        return Err(format!("{line}: expected `group` or `module`"));
                    }
                    index += usize::from(has_parentheses);
                    exclusion
                }
                _ => return Err(format!("{line}: this option is not supported")),
            };
            for library in &mut *libraries {
                library.exclusions.push(exclusion.clone());
            }
        }
        Ok(index)
    }
}

fn last_name(path: &str) -> &str {
    path.rsplit('.').next().unwrap_or(path)
}

/// Reads `group:artifact:version`, where the version can be missing.
fn library(text: &str, line: usize) -> Result<Dependency, String> {
    let parts: Vec<&str> = text.split(':').collect();
    let (group, artifact, version, classifier) = match parts[..] {
        [group, artifact] => (group, artifact, None, None),
        [group, artifact, version] => (group, artifact, Some(version), None),
        [group, artifact, version, classifier] => {
            (group, artifact, Some(version), Some(classifier))
        }
        _ => {
            return Err(format!(
                "{line}: expected \"group:name:version\", found \"{text}\""
            ));
        }
    };
    let library = Dependency {
        group: group.to_owned(),
        artifact: artifact.to_owned(),
        version: version.map(str::to_owned),
        classifier: classifier.map(str::to_owned),
        ..Dependency::default()
    };
    check(&library, line)?;
    Ok(library)
}

fn check(library: &Dependency, line: usize) -> Result<(), String> {
    if library.group.is_empty() || library.artifact.is_empty() {
        return Err(format!("{line}: a library needs a group and a name"));
    }
    match &library.version {
        Some(version) if version.ends_with('+') => Err(format!(
            "{line}: {}:{}:{version}: only fixed versions are supported",
            library.group, library.artifact
        )),
        _ => Ok(()),
    }
}

/// Compares versions like Gradle, which uses the newest one of each library.
pub(super) fn compare_versions(a: &str, b: &str) -> Ordering {
    #[derive(PartialEq, Eq, PartialOrd, Ord)]
    enum Part<'a> {
        /// Those that Gradle knows, with their order, and all others in between.
        Text(u8, &'a str),
        /// The digits without zeros in front, by their number first.
        Number(usize, &'a str),
    }
    fn parts(version: &str) -> Vec<Part<'_>> {
        let mut parts = Vec::new();
        for group in version.split(['.', '-', '_', '+']) {
            let mut rest = group;
            while let Some(first) = rest.chars().next() {
                let is_number = first.is_ascii_digit();
                let end = rest.find(|c: char| c.is_ascii_digit() != is_number);
                let (part, after) = rest.split_at(end.unwrap_or(rest.len()));
                rest = after;
                parts.push(if is_number {
                    let digits = part.trim_start_matches('0');
                    Part::Number(digits.len(), digits)
                } else {
                    let rank = match &*part.to_ascii_lowercase() {
                        "dev" => 0,
                        "rc" => 2,
                        "snapshot" => 3,
                        "final" => 4,
                        "ga" => 5,
                        "release" => 6,
                        "sp" => 7,
                        _ => 1,
                    };
                    Part::Text(rank, if rank == 1 { part } else { "" })
                });
            }
        }
        parts
    }
    let (a, b) = (parts(a), parts(b));
    let common = a.len().min(b.len());
    // `1.0.1` is newer than `1.0`, but `1.0-beta` is older.
    let longer = |rest: &[Part<'_>]| match rest.first() {
        None => Ordering::Equal,
        Some(Part::Number(..)) => Ordering::Greater,
        Some(Part::Text(..)) => Ordering::Less,
    };
    a[..common]
        .cmp(&b[..common])
        .then_with(|| longer(&a[common..]))
        .then_with(|| longer(&b[common..]).reverse())
}

fn tokenize(text: &str) -> Result<Vec<Token>, String> {
    let mut tokens = Vec::new();
    let mut line = 1;
    let mut rest = text.trim_start_matches('\u{feff}');
    while let Some(first) = rest.chars().next() {
        let start = line;
        let is_name = |c: char| c.is_alphanumeric() || c == '_';
        let length = if rest.starts_with("//") {
            rest.find('\n').unwrap_or(rest.len())
        } else if rest.starts_with("/*") {
            let end = rest.find("*/");
            end.ok_or_else(|| format!("{line}: this comment has no end"))? + 2
        } else if first == '"' || first == '\'' {
            let (value, length) =
                string(rest, first).ok_or_else(|| format!("{line}: this text has no end"))?;
            tokens.push(Token {
                kind: TokenKind::Text(value, first == '"'),
                line,
            });
            length
        } else if is_name(first) {
            let end = rest.find(|c| !is_name(c) && c != '.');
            let word = rest[..end.unwrap_or(rest.len())].trim_end_matches('.');
            tokens.push(Token {
                kind: TokenKind::Word(word.to_owned()),
                line,
            });
            word.len()
        } else {
            if !first.is_whitespace() {
                tokens.push(Token {
                    kind: TokenKind::Symbol(first),
                    line,
                });
            }
            first.len_utf8()
        };
        line = start + rest[..length].matches('\n').count();
        rest = &rest[length..];
    }
    Ok(tokens)
}

/// Reads the string at the start of a text. Returns its value and its length with the quotes.
fn string(text: &str, quote: char) -> Option<(String, usize)> {
    let long = quote.to_string().repeat(3);
    if let Some(rest) = text.strip_prefix(&long) {
        let end = rest.find(&long)?;
        return Some((rest[..end].to_owned(), end + 6));
    }
    let mut value = String::new();
    let mut characters = text.char_indices().skip(1);
    while let Some((index, c)) = characters.next() {
        match c {
            '\n' => return None,
            '\\' => value.push(characters.next()?.1),
            _ if c == quote => return Some((value, index + 1)),
            _ => value.push(c),
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn declared(script: &str) -> Result<String, String> {
        let declared = Script::new(script, "fromFile = 7\n# no = 1")?.declared()?;
        let describe = |library: &Dependency| {
            let exclusions = library.exclusions.iter();
            let exclusions: String = exclusions.map(|(a, b)| format!(" -{a}:{b}")).collect();
            let version = library.version.as_deref().unwrap_or("?");
            format!(
                "{}:{}:{version}{exclusions}",
                library.group, library.artifact
            )
        };
        let libraries = declared.libraries.iter().map(describe);
        let platforms = declared.platforms.iter().map(|l| describe(l) + " platform");
        Ok(libraries.chain(platforms).collect::<Vec<_>>().join("; "))
    }

    #[test]
    fn libraries_can_be_written_in_the_usual_ways() {
        let script = r#"
            // implementation 'no:no:1'
            buildscript { dependencies { classpath 'no:no:1' } }
            plugins { id 'java' }
            def v = '1.2'
            ext { w = "${v}.3" }
            /* dependencies { foo } */
            dependencies {
                implementation 'a:a:1'
                implementation("a:b:$v") { exclude group: 'x', module: "y"; }
                api group: 'a', name: 'c', version: w
                runtimeOnly 'a:d:1', "a:e:${project.w}"
                testImplementation('no:no:1') {
                    because 'no'
                }
                testRuntimeOnly libs.junit
                annotationProcessor 'no:no:1'
                compileOnly "a:f:$fromFile"; compile 'a:g'
                implementation platform('p:p:1')
                implementation('a:h:1') {
                    transitive = false
                }
            }
        "#;
        let script = script.replace("\"y\"; }", "\"y\" }");
        assert_eq!(
            declared(&script).unwrap(),
            "a:a:1; a:b:1.2 -x:y; a:c:1.2.3; a:d:1; a:e:1.2.3; a:f:7; a:g:?; a:h:1 -*:*; \
             p:p:1 platform"
        );
        let kotlin = r#"
            val v by extra("0")
            extra["w"] = "2"
            dependencies {
                implementation("a:a:${extra.w}")
                implementation(group = "a", name = "b", version = "1")
                implementation(platform("p:p:1"))
                implementation("a:c:1") { exclude(group = "x") }
            }
        "#;
        assert_eq!(
            declared(kotlin).unwrap(),
            "a:a:2; a:b:1; a:c:1 -x:*; p:p:1 platform"
        );
        assert_eq!(declared("").unwrap(), "");
    }

    #[test]
    fn everything_else_is_an_error() {
        for (statement, message) in [
            (
                "implementation project(':a')",
                "2: projects that use another project are not supported yet",
            ),
            (
                "implementation libs.a.b",
                "2: version catalogs are not supported yet; write `libs.a.b` as \"group:name:version\"",
            ),
            (
                "implementation files('a.jar')",
                "2: `files` is not supported; put the source code of the library into `libs`",
            ),
            (
                "implementation \"a:b:$x\"",
                "2: the value of `x` is not known",
            ),
            (
                "implementation 'a:b:1.+'",
                "2: a:b:1.+: only fixed versions are supported",
            ),
            (
                "implementation 'a'",
                "2: expected \"group:name:version\", found \"a\"",
            ),
            (
                "implementation ':b:1'",
                "2: a library needs a group and a name",
            ),
            (
                "implementation 'a:b:1' + x",
                "2: this library is written in an unknown way",
            ),
            (
                "implementation(",
                "2: this library is written in an unknown way",
            ),
            (
                "implementation('a:b:1') { force = true }",
                "2: this option is not supported",
            ),
            (
                "constraints { }",
                "2: `constraints` in `dependencies` is not supported",
            ),
            ("'x'", "2: expected the name of a configuration"),
            ("implementation 'a", "2: this text has no end"),
            ("/*", "2: this comment has no end"),
        ] {
            let script = format!("dependencies {{\n{statement}\n}}");
            assert_eq!(declared(&script).unwrap_err(), message, "{statement}");
        }
        let script = "a = \"$b\"\nb = \"$a\"\ndependencies { api \"x:y:$a\" }";
        assert!(declared(script).unwrap_err().ends_with("contains itself"));
        let script = "a = '1'\na = '2'\ndependencies { api \"x:y:$a\" }";
        assert_eq!(
            declared(script).unwrap_err(),
            "3: the value of `a` is not known"
        );
        // However a file is cut off, there is no panic.
        let script = "dependencies { api('a:b:1') { exclude(group: 'é') } }";
        for (end, _) in script.char_indices() {
            let _ = declared(&script[..end]);
        }
    }

    #[test]
    fn scripts_name_the_main_class() {
        for script in [
            "application { mainClass = 'a.B' }",
            "application { mainClass.set(\"a.B\") }",
            "mainClassName = 'a.B'",
            "def p = 'a'\nmainClassName = \"$p.B\"",
            "jar { manifest { attributes 'Main-Class': 'a.B' } }",
            "attributes[\"Main-Class\"] = \"a.B\"",
            "attributes(\"Main-Class\" to \"a.B\")",
        ] {
            let script = Script::new(script, "").unwrap();
            assert_eq!(script.main_class().as_deref(), Some("a.B"));
        }
        let script = Script::new("mainClass = x\ny = 'z'", "").unwrap();
        assert_eq!(script.main_class(), None);
    }

    #[test]
    fn versions_have_the_order_of_gradle() {
        let versions = [
            "1.0-dev",
            "1.0-alpha",
            "1.0-beta",
            "1.0-rc1",
            "1.0-rc2",
            "1.0-SNAPSHOT",
            "1.0-final",
            "1.0-RELEASE",
            "1.0",
            "1.0.1",
            "1.2",
            "1.10",
            "2",
        ];
        for (index, a) in versions.iter().enumerate() {
            for (other, b) in versions.iter().enumerate() {
                assert_eq!(compare_versions(a, b), index.cmp(&other), "{a} {b}");
            }
        }
        assert_eq!(compare_versions("1.01", "1.1"), Ordering::Equal);
    }
}
