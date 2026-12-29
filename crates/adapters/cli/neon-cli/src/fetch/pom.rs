//! What a `pom.xml` says about the libraries that a project needs.
//!
//! This follows Maven for everything that decides between libraries and versions: parents,
//! properties, `dependencyManagement` with imports, scopes, exclusions, and that the shortest way
//! to a library decides on its version. Profiles, plugins and other repositories are ignored.

use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::path::Path;
use std::rc::Rc;

use super::repository::{Coordinates, Repository};
use super::xml::{self, Element};

/// The most parents or imports that lead from one file to another.
const MAXIMUM_DEPTH: usize = 20;

/// The most properties that are replaced in one text, since they could contain each other.
const MAXIMUM_REPLACEMENTS: usize = 100;

/// A dependency as a file declares it. Values can be missing until others are applied.
#[derive(Debug, Clone, Default)]
struct Dependency {
    group: String,
    artifact: String,
    version: Option<String>,
    scope: Option<String>,
    kind: Option<String>,
    classifier: Option<String>,
    is_optional: bool,
    /// Pairs of a group and an artifact, or `*` for any.
    exclusions: Vec<(String, String)>,
}

impl Dependency {
    fn new(element: &Element) -> Self {
        let text = |name| element.text_of(name).map(str::to_owned);
        let exclusions = element.children_of("exclusions").map(|exclusion| {
            let name = |name| exclusion.text_of(name).unwrap_or("*").to_owned();
            (name("groupId"), name("artifactId"))
        });
        Self {
            group: text("groupId").unwrap_or_default(),
            artifact: text("artifactId").unwrap_or_default(),
            version: text("version"),
            scope: text("scope"),
            kind: text("type").filter(|kind| kind != "jar"),
            classifier: text("classifier"),
            is_optional: element.text_of("optional") == Some("true"),
            exclusions: exclusions.collect(),
        }
    }

    /// Declarations with the same key replace each other.
    fn key(&self) -> [&str; 4] {
        [
            &self.group,
            &self.artifact,
            self.kind.as_deref().unwrap_or("jar"),
            self.classifier.as_deref().unwrap_or(""),
        ]
    }

    fn coordinates(&self) -> Coordinates {
        // `[1.0]` means exactly this version.
        let version = self.version.as_deref().unwrap_or_default();
        let exact = version
            .strip_prefix('[')
            .and_then(|rest| rest.strip_suffix(']'));
        let exact = exact.filter(|version| !version.contains(','));
        Coordinates {
            group: self.group.clone(),
            artifact: self.artifact.clone(),
            version: exact.unwrap_or(version).to_owned(),
        }
    }

    /// Takes what is missing from the declaration in `dependencyManagement`.
    fn complete(&mut self, managed: &[Self]) {
        let Some(other) = managed.iter().find(|other| other.key() == self.key()) else {
            return;
        };
        if self.version.is_none() {
            self.version.clone_from(&other.version);
        }
        if self.scope.is_none() {
            self.scope.clone_from(&other.scope);
        }
        if self.exclusions.is_empty() {
            self.exclusions.clone_from(&other.exclusions);
        }
    }
}

/// A file together with its parents.
#[derive(Debug, Default)]
struct Model {
    dependencies: Vec<Dependency>,
    managed: Vec<Dependency>,
    licenses: Vec<String>,
}

/// What files say before their properties are applied.
#[derive(Debug, Default)]
struct Raw {
    group: Option<String>,
    artifact: Option<String>,
    version: Option<String>,
    parent_version: Option<String>,
    properties: HashMap<String, String>,
    dependencies: Vec<Dependency>,
    managed: Vec<Dependency>,
    licenses: Vec<String>,
}

impl Raw {
    /// Reads one file.
    fn new(project: &Element) -> Self {
        let text = |name| project.text_of(name).map(str::to_owned);
        let properties = project.children_of("properties");
        let properties = properties.map(|child| (child.name.clone(), child.text().to_owned()));
        let list = |parent: &Element| {
            let dependencies = parent.children_of("dependencies");
            let dependencies = dependencies.filter(|child| child.name == "dependency");
            dependencies.map(Dependency::new).collect()
        };
        let licenses = project.children_of("licenses");
        let licenses = licenses.filter_map(|license| license.text_of("name"));
        Self {
            group: text("groupId"),
            artifact: text("artifactId"),
            version: text("version"),
            parent_version: None,
            properties: properties.collect(),
            dependencies: list(project),
            managed: project
                .child("dependencyManagement")
                .map(list)
                .unwrap_or_default(),
            licenses: licenses.map(str::to_owned).collect(),
        }
    }

    /// Adds what a parent says and this file does not.
    fn inherit(&mut self, parent: Self) {
        self.parent_version.clone_from(&parent.version);
        self.group = self.group.take().or(parent.group);
        self.version = self.version.take().or(parent.version);
        for (name, value) in parent.properties {
            self.properties.entry(name).or_insert(value);
        }
        add_missing(&mut self.dependencies, parent.dependencies);
        add_missing(&mut self.managed, parent.managed);
        if self.licenses.is_empty() {
            self.licenses = parent.licenses;
        }
    }

    fn property(&self, name: &str) -> Option<&str> {
        let own = name
            .strip_prefix("project.")
            .or_else(|| name.strip_prefix("pom."));
        let value = match own.unwrap_or(name) {
            "groupId" => &self.group,
            "artifactId" => &self.artifact,
            "version" => &self.version,
            "parent.version" if own.is_some() => &self.parent_version,
            _ => &None,
        };
        value
            .as_deref()
            .or_else(|| self.properties.get(name).map(String::as_str))
    }

    /// Replaces properties such as `${name}`. Unknown ones stay, since they may not matter.
    fn replace(&self, text: &str, left: &mut usize) -> String {
        let mut result = String::new();
        let mut rest = text;
        while let Some((before, after)) = rest.split_once("${") {
            result += before;
            let found = after.split_once('}');
            let value = found.and_then(|(name, after)| Some((self.property(name)?, after)));
            match value {
                Some((value, after)) if *left > 0 => {
                    *left -= 1;
                    result += &self.replace(value, left);
                    rest = after;
                }
                _ => {
                    result += "${";
                    rest = after;
                }
            }
        }
        result + rest
    }

    fn replace_all(&self, dependencies: &[Dependency]) -> Vec<Dependency> {
        let replace = |text: &String| self.replace(text, &mut MAXIMUM_REPLACEMENTS.clone());
        let dependencies = dependencies.iter().map(|dependency| Dependency {
            group: replace(&dependency.group),
            artifact: replace(&dependency.artifact),
            version: dependency.version.as_ref().map(replace),
            scope: dependency.scope.as_ref().map(replace),
            classifier: dependency.classifier.as_ref().map(replace),
            ..dependency.clone()
        });
        dependencies.collect()
    }
}

fn add_missing(dependencies: &mut Vec<Dependency>, more: Vec<Dependency>) {
    for dependency in more {
        if !dependencies
            .iter()
            .any(|known| known.key() == dependency.key())
        {
            dependencies.push(dependency);
        }
    }
}

/// A library that a project needs.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Library {
    pub(crate) coordinates: Coordinates,
    pub(crate) licenses: Vec<String>,
    /// The library that needs it, unless the project itself does.
    pub(crate) needed_by: Option<Coordinates>,
}

/// Reads files and remembers them.
struct Reader<'r> {
    repository: &'r Repository,
    models: HashMap<Coordinates, Rc<Model>>,
}

/// Finds all libraries that a project needs, given the path of its `pom.xml`.
pub(crate) fn libraries(path: &Path, repository: &Repository) -> Result<Vec<Library>, String> {
    let mut reader = Reader {
        repository,
        models: HashMap::new(),
    };
    let project = reader.project(path)?;
    let mut libraries = Vec::new();
    let mut known = HashSet::new();
    // Those that are fewer steps away come first, and then those that are declared first.
    let mut pending: VecDeque<(Dependency, Option<Coordinates>)> = VecDeque::new();
    for dependency in &project.dependencies {
        if dependency.scope.as_deref() != Some("test") {
            pending.push_back((dependency.clone(), None));
        }
    }
    while let Some((dependency, needed_by)) = pending.pop_front() {
        if !known.insert((dependency.group.clone(), dependency.artifact.clone())) {
            continue;
        }
        let coordinates = dependency.coordinates();
        let context = |problem: String| match &needed_by {
            Some(library) => format!("{problem} (needed by {library})"),
            None => problem,
        };
        if coordinates.version.is_empty() {
            return Err(context(format!(
                "{}:{} has no version",
                coordinates.group, coordinates.artifact
            )));
        }
        if dependency.scope.as_deref() == Some("system") {
            return Err(context(format!(
                "{coordinates}: the scope `system` is not supported"
            )));
        }
        if let Some(classifier) = &dependency.classifier {
            return Err(context(format!(
                "{coordinates}: the classifier `{classifier}` is not supported"
            )));
        }
        let model = reader.model(&coordinates, 0).map_err(context)?;
        for next in &model.dependencies {
            let mut next = next.clone();
            // The project decides on the versions of all libraries, however they are needed.
            if let Some(managed) = project
                .managed
                .iter()
                .find(|other| other.key() == next.key())
            {
                next.version = managed.version.clone().or(next.version);
                next.scope = managed.scope.clone().or(next.scope);
                next.exclusions.extend(managed.exclusions.iter().cloned());
            }
            let is_needed = matches!(next.scope.as_deref(), None | Some("compile" | "runtime"));
            let is_excluded = dependency.exclusions.iter().any(|(group, artifact)| {
                (group == "*" || *group == next.group)
                    && (artifact == "*" || *artifact == next.artifact)
            });
            if !is_needed || next.is_optional || is_excluded {
                continue;
            }
            next.exclusions
                .extend(dependency.exclusions.iter().cloned());
            pending.push_back((next, Some(coordinates.clone())));
        }
        // Others only name more libraries.
        if dependency.kind.as_deref() != Some("pom") {
            libraries.push(Library {
                coordinates,
                licenses: model.licenses.clone(),
                needed_by,
            });
        }
    }
    Ok(libraries)
}

impl Reader<'_> {
    /// Reads the file of the project itself. Its parent can be in another folder.
    fn project(&mut self, path: &Path) -> Result<Model, String> {
        let describe = |problem: String| format!("{}: {problem}", path.display());
        let read = |path: &Path| {
            let bytes = fs::read(path).map_err(|error| error.to_string())?;
            parse(&bytes)
        };
        let project = read(path).map_err(describe)?;
        let mut raw = Raw::new(&project);
        if let Some(parent) = project.child("parent") {
            let coordinates = Dependency::new(parent).coordinates();
            let relative = match parent.child("relativePath") {
                Some(path) => path.text(),
                None => "../pom.xml",
            };
            let mut file = path.parent().unwrap_or(Path::new("")).join(relative);
            if file.is_dir() {
                file.push("pom.xml");
            }
            // As with Maven, the file only counts if it is the right one.
            let local = Some(file).filter(|file| !relative.is_empty() && file.is_file());
            let local = local.and_then(|file| read(&file).ok()).filter(|local| {
                let own = Raw::new(local);
                own.artifact.as_ref() == Some(&coordinates.artifact)
                    && own
                        .version
                        .is_none_or(|version| version == coordinates.version)
            });
            raw.inherit(match local {
                Some(project) => self.with_parents(&project, 1)?,
                None => self.raw(&coordinates, 1)?,
            });
        }
        self.finish(&raw, 0).map_err(describe)
    }

    /// Reads the file of a library, unless that has happened already.
    fn model(&mut self, library: &Coordinates, depth: usize) -> Result<Rc<Model>, String> {
        if let Some(model) = self.models.get(library) {
            return Ok(Rc::clone(model));
        }
        let raw = self.raw(library, depth)?;
        let model = Rc::new(self.finish(&raw, depth)?);
        self.models.insert(library.clone(), Rc::clone(&model));
        Ok(model)
    }

    /// Reads a file and all of its parents.
    fn raw(&self, library: &Coordinates, depth: usize) -> Result<Raw, String> {
        if depth > MAXIMUM_DEPTH {
            return Err(format!("{library}: too many files lead to this one"));
        }
        let bytes = self.repository.read(library, ".pom")?;
        let bytes = bytes.ok_or_else(|| format!("{library} is not in the repository"))?;
        let project = parse(&bytes).map_err(|problem| format!("{library}: {problem}"))?;
        self.with_parents(&project, depth)
    }

    fn with_parents(&self, project: &Element, depth: usize) -> Result<Raw, String> {
        let mut raw = Raw::new(project);
        if let Some(parent) = project.child("parent") {
            let parent = Dependency::new(parent).coordinates();
            raw.inherit(self.raw(&parent, depth + 1)?);
        }
        Ok(raw)
    }

    /// Applies properties, imports and `dependencyManagement`.
    fn finish(&mut self, raw: &Raw, depth: usize) -> Result<Model, String> {
        let is_import = |dependency: &Dependency| dependency.scope.as_deref() == Some("import");
        let all = raw.replace_all(&raw.managed);
        let (imports, mut managed): (Vec<_>, Vec<_>) = all.into_iter().partition(is_import);
        for import in imports {
            let model = self.model(&import.coordinates(), depth + 1)?;
            add_missing(&mut managed, model.managed.clone());
        }
        let mut dependencies = raw.replace_all(&raw.dependencies);
        for dependency in &mut dependencies {
            dependency.complete(&managed);
        }
        Ok(Model {
            dependencies,
            managed,
            licenses: raw.licenses.clone(),
        })
    }
}

fn parse(bytes: &[u8]) -> Result<Element, String> {
    // Only the names of people are not in ASCII.
    let text = String::from_utf8_lossy(bytes);
    let project = xml::parse(text.trim_start_matches('\u{feff}'))?;
    if project.name != "project" {
        return Err("the outermost element must be `project`".to_owned());
    }
    Ok(project)
}
