//! Packages, imports, and which code can use a class or member.

use std::collections::HashMap;

use crate::ast::{self, Access, Import};
use crate::classes::{ClassIndex, Classes, Method};
use crate::error::{JavaError, LIBRARY_FILE, Position};

type Result<T> = std::result::Result<T, JavaError>;

/// The position of a package in [`Packages::names`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PackageIndex(usize);

/// The packages of the program and the names that each file can use.
#[derive(Default)]
pub(crate) struct Packages<'a> {
    names: Vec<String>,
    files: Vec<FileNames<'a>>,
    /// The classes that are not nested, by their names.
    classes: HashMap<&'a str, Vec<(PackageIndex, ClassIndex)>>,
    /// The classes of dependencies whose files cannot be used, by package and name.
    failures: HashMap<(String, String), &'a JavaError>,
}

/// What a file imports.
struct FileNames<'a> {
    package: PackageIndex,
    /// The classes with an import of their own, and their full names. There is no class if the
    /// library lacks it, or a dependency has a problem.
    single: HashMap<&'a str, (Option<ClassIndex>, &'a [String])>,
    /// The packages of which all classes are imported, as they are written.
    packages: Vec<String>,
    /// The classes of which all nested classes are imported.
    classes: Vec<ClassIndex>,
    /// Classes of static imports, with the name of the members or `None` for all.
    static_members: Vec<(ClassIndex, Option<&'a str>)>,
    is_dependency: bool,
}

impl<'a> Packages<'a> {
    /// Whether a file belongs to a library that the program uses.
    pub(crate) fn is_dependency(&self, file: u32) -> bool {
        let file = self.files.get(file as usize);
        file.is_some_and(|file| file.is_dependency)
    }

    /// Why the file of a class cannot be used at all.
    fn failure(&self, package: &str, class: &str) -> Option<&'a JavaError> {
        let key = (package.to_owned(), class.to_owned());
        self.failures.get(&key).copied()
    }

    /// Finds such a class by a full name.
    fn failure_in(&self, path: &[String]) -> Option<&'a JavaError> {
        (1..path.len()).find_map(|count| self.failure(&path[..count].join("."), &path[count]))
    }

    /// Finds a class of the program by its package and its name there. That of a nested class
    /// contains those around it.
    pub(crate) fn compiled_class(
        &self,
        package: &str,
        name: &str,
        position: Position,
    ) -> Result<ClassIndex> {
        if let Some(problem) = self.failure(package, name) {
            return Err(problem.clone());
        }
        let found = self.index_of(package);
        let found = found.and_then(|package| self.class(package, name));
        match found {
            Some(class) => Ok(class),
            None if package.is_empty() => {
                position.semantic(format!("the archive has no class `{name}`"))
            }
            None => position.semantic(format!("the archive has no class `{package}.{name}`")),
        }
    }

    fn index_of(&self, name: &str) -> Option<PackageIndex> {
        let mut names = self.names.iter();
        names.position(|known| known == name).map(PackageIndex)
    }

    /// Adds the next file of the program, without its imports.
    pub(crate) fn add_file(&mut self, file: &'a ast::File) -> PackageIndex {
        let name = file.package.join(".");
        if let Some((class, problem)) = &file.failure {
            self.failures.insert((name.clone(), class.clone()), problem);
        }
        let package = self.index_of(&name).unwrap_or_else(|| {
            self.names.push(name);
            PackageIndex(self.names.len() - 1)
        });
        self.files.push(FileNames {
            package,
            single: HashMap::new(),
            packages: Vec::new(),
            classes: Vec::new(),
            static_members: Vec::new(),
            is_dependency: file.is_dependency,
        });
        package
    }

    pub(crate) fn add_class(
        &mut self,
        source: &'a ast::Class,
        package: PackageIndex,
        index: ClassIndex,
    ) -> Result<()> {
        if self.class(package, &source.name).is_some() {
            return source
                .position
                .semantic(format!("class `{}` is already defined", source.name));
        }
        let classes = self.classes.entry(&source.name).or_default();
        classes.push((package, index));
        Ok(())
    }

    fn class(&self, package: PackageIndex, name: &str) -> Option<ClassIndex> {
        let mut classes = self.classes.get(name)?.iter();
        let found = classes.find(|(other, _)| *other == package)?;
        Some(found.1)
    }

    pub(crate) fn file_count(&self) -> u32 {
        u32::try_from(self.files.len()).unwrap_or(LIBRARY_FILE)
    }

    /// What goes in front of the names of classes in a package, except in the one that the
    /// program starts in.
    pub(crate) fn prefix(&self, package: PackageIndex) -> String {
        match &*self.names[package.0] {
            "" => String::new(),
            _ if package.0 == 0 => String::new(),
            name => format!("{name}."),
        }
    }
}

impl<'a> Classes<'a> {
    /// The package of a class of the program.
    fn package(&self, class: ClassIndex) -> Option<PackageIndex> {
        let class = &self.list[class.0];
        let file = self.packages.files.get(class.source.position.file as usize);
        file.filter(|_| !class.is_library).map(|file| file.package)
    }

    /// The name of the package of a class, followed by a dot unless there is none.
    pub(crate) fn package_prefix(&self, class: ClassIndex) -> String {
        match self
            .package(class)
            .map(|package| &*self.packages.names[package.0])
        {
            None | Some("") => String::new(),
            Some(name) => format!("{name}."),
        }
    }

    fn is_same_package(&self, class: ClassIndex, other: ClassIndex) -> bool {
        self.package(class) == self.package(other)
    }

    /// Finds out what the imports of a file mean.
    pub(crate) fn add_imports(&mut self, number: usize, file: &'a ast::File) -> Result<()> {
        for import in &file.imports {
            let path = &import.path[..];
            if import.is_static {
                let (class, member) = match path.split_last() {
                    Some((member, class)) if !import.is_for_all => (class, Some(&**member)),
                    _ => (path, None),
                };
                let found = match self.imported_class(class, number, import) {
                    // It only matters if the program uses it.
                    Err(_) | Ok(None) if file.is_dependency => continue,
                    result => result?,
                };
                let Some(class) = found else {
                    if let Some(problem) = self.packages.failure_in(class) {
                        return Err(problem.clone());
                    }
                    let name = class.join(".");
                    return import.position.unsupported(format!("the class `{name}`"));
                };
                let members = &mut self.packages.files[number].static_members;
                members.push((class, member));
                continue;
            }
            if import.is_for_all {
                let name = path.join(".");
                // Files are only read if they are needed, so there can be packages without
                // classes here.
                let is_class = self.packages.index_of(&name).is_none()
                    && (self.in_packages(path).is_some() || self.find_in_library(path).is_some());
                let class = match self.imported_class(path, number, import) {
                    _ if !is_class => None,
                    Err(_) if file.is_dependency => None,
                    result => result?,
                };
                let names = &mut self.packages.files[number];
                match class {
                    Some(class) => names.classes.push(class),
                    None => names.packages.push(name),
                }
                continue;
            }
            // The library lacks some classes. That only matters if the program uses them.
            let class = match self.imported_class(path, number, import) {
                Err(_) if file.is_dependency => None,
                result => result?,
            };
            let Some(name) = path.last() else {
                continue;
            };
            let names = &self.packages.files[number];
            let own = self.packages.class(names.package, name);
            let is_own = own.is_some_and(|own| {
                self.list[own.0].source.position.file as usize == number && class != Some(own)
            });
            let other = names.single.get(&**name);
            if is_own || other.is_some_and(|(other, _)| *other != class) {
                return import
                    .position
                    .semantic(format!("`{name}` already means another class in this file"));
            }
            let single = &mut self.packages.files[number].single;
            single.insert(name, (class, path));
        }
        Ok(())
    }

    /// Finds the class with a full name, or `None` if the library does not have it.
    fn imported_class(
        &self,
        path: &[String],
        file: usize,
        import: &Import,
    ) -> Result<Option<ClassIndex>> {
        let package = self.packages.files[file].package;
        let (mut class, count) = match self.in_packages(path) {
            Some((class, count)) => {
                if self.list[class.0].source.access != Access::Public
                    && self.package(class) != Some(package)
                {
                    let name = path[..count].join(".");
                    return import
                        .position
                        .semantic(format!("class `{name}` is not public"));
                }
                (class, count)
            }
            None => match self.find_in_library(path) {
                Some(found) => found,
                None if path[0] == "java" || self.packages.failure_in(path).is_some() => {
                    return Ok(None);
                }
                None => {
                    let name = path.join(".");
                    return import
                        .position
                        .semantic(format!("cannot find the class `{name}`"));
                }
            },
        };
        for name in &path[count..] {
            let Some(nested) = self.find_member(class, name) else {
                let outer = &self.list[class.0];
                return if outer.is_library {
                    Ok(None)
                } else {
                    import
                        .position
                        .semantic(format!("class `{}` has no class `{name}`", outer.name))
                };
            };
            let access = self.list[nested.0].source.access;
            let is_usable = self.list[nested.0].is_library
                || access == Access::Public
                || access != Access::Private && self.package(nested) == Some(package)
                || self.list[class.0].source.position.file as usize == file;
            if !is_usable {
                let name = &self.list[nested.0].name;
                return import
                    .position
                    .semantic(format!("class `{name}` cannot be used here"));
            }
            class = nested;
        }
        Ok(Some(class))
    }

    /// Finds the class of the program that a full name begins with, and how many of the names
    /// belong to it.
    fn in_packages(&self, path: &[String]) -> Option<(ClassIndex, usize)> {
        (1..path.len()).find_map(|count| {
            let package = self.packages.index_of(&path[..count].join("."))?;
            let class = self.packages.class(package, &path[count])?;
            Some((class, count + 1))
        })
    }

    /// Finds a class by its full name, unless code in class `from` cannot use it.
    pub(crate) fn find_in_package(
        &self,
        path: &[String],
        from: ClassIndex,
    ) -> Option<(ClassIndex, usize)> {
        if self.list[from.0].is_library {
            return self.find_in_library(path);
        }
        let found = self.in_packages(path);
        let found = found.filter(|&(class, _)| self.can_use_class(class, from));
        found.or_else(|| self.find_in_library(path))
    }

    /// Finds a class that is not nested, by the name that code in class `from` uses.
    pub(crate) fn find_in_file(&self, name: &str, from: ClassIndex) -> Option<ClassIndex> {
        if self.list[from.0].is_library {
            return self.in_library(name);
        }
        let names = self.names_for(from)?;
        let is_usable = |class: &ClassIndex| self.list[class.0].problem.is_none();
        if let Some(&(class, _)) = names.single.get(name) {
            return class.filter(is_usable);
        }
        if let Some(class) = self.packages.class(names.package, name) {
            return Some(class).filter(is_usable);
        }
        // This hides others as well.
        let package = &self.packages.names[names.package.0];
        if self.packages.failure(package, name).is_some() {
            return None;
        }
        match self.imported_with_others(name, from)[..] {
            // The library's classes can be used without an import.
            [] => self.in_library(name).filter(|_| !name.starts_with('$')),
            [class] => Some(class),
            _ => None,
        }
    }

    fn names_for(&self, class: ClassIndex) -> Option<&FileNames<'a>> {
        let file = self.list[class.0].source.position.file;
        self.packages.files.get(file as usize)
    }

    /// Lists the classes of a name that imports with `*`, and static ones, make visible.
    fn imported_with_others(&self, name: &str, from: ClassIndex) -> Vec<ClassIndex> {
        let Some(names) = self.names_for(from) else {
            return Vec::new();
        };
        let members = names.static_members.iter();
        let members = members.filter(|(_, member)| member.is_none_or(|member| member == name));
        let holders = names.classes.iter().chain(members.map(|(class, _)| class));
        let nested = holders.filter_map(|&class| self.find_member(class, name));
        let own = names.packages.iter().filter_map(|package| {
            let package = self.packages.index_of(package)?;
            self.packages.class(package, name)
        });
        let mut found: Vec<ClassIndex> = Vec::new();
        for class in nested.chain(own) {
            if !found.contains(&class) && self.can_use_class(class, from) {
                found.push(class);
            }
        }
        if !found.is_empty()
            && let Some(class) = self.in_library(name).filter(|_| !name.starts_with('$'))
            && !found.contains(&class)
        {
            let full_name = self.runtime_name(class);
            let package = full_name
                .rsplit_once('.')
                .map_or("", |(package, _)| package);
            if package == "java.lang" || names.packages.iter().any(|other| other == package) {
                found.push(class);
            }
        }
        found
    }

    /// Finds the class that a static import takes a member from, if it has one that suits. Imports
    /// of single names hide those of whole classes.
    pub(crate) fn find_import(
        &self,
        name: &str,
        from: ClassIndex,
        position: Position,
        has_member: impl Fn(ClassIndex) -> bool,
    ) -> Result<Option<ClassIndex>> {
        let Some(names) = self.names_for(from) else {
            return Ok(None);
        };
        for is_single in [true, false] {
            let imports = names.static_members.iter();
            let mut found = imports
                .filter(|(class, member)| {
                    member.map_or(!is_single, |member| is_single && member == name)
                        && has_member(*class)
                })
                .map(|(class, _)| *class);
            if let Some(class) = found.next() {
                return if found.all(|other| other == class) {
                    Ok(Some(class))
                } else {
                    position.unsupported(format!("static imports of `{name}` from several classes"))
                };
            }
        }
        Ok(None)
    }

    /// Whether names in code of class `from` can refer to a class of the program that is not the
    /// library's.
    pub(crate) fn is_redefined(&self, name: &str, from: ClassIndex) -> bool {
        let found = self.find(name, from);
        found.is_some_and(|class| !self.list[class.0].is_library)
    }

    /// Reports why names cannot refer to a class, if there is more to say than that it is not
    /// known.
    pub(crate) fn explain(
        &self,
        position: Position,
        path: &[String],
        from: ClassIndex,
    ) -> Result<()> {
        if self.list[from.0].is_library {
            return Ok(());
        }
        // Libraries have their problems in their own files.
        let report = |problem: &JavaError| {
            let mut problem = problem.clone();
            if !self.packages.is_dependency(position.file) {
                problem.needed_by = Some((position.file, position.line));
            }
            Err(problem)
        };
        if let Some(mut class) = self.find(&path[0], from) {
            for name in &path[1..] {
                let Some(nested) = self.find_member(class, name) else {
                    break;
                };
                if let Some(problem) = &self.list[nested.0].problem {
                    return report(problem);
                }
                class = nested;
            }
            return Ok(());
        }
        let mut around = std::iter::successors(Some(from), |class| self.list[class.0].outer);
        let nested = around.find_map(|class| self.find_member(class, &path[0]));
        if let Some(problem) = nested.and_then(|class| self.list[class.0].problem.as_ref()) {
            return report(problem);
        }
        let candidates = self.imported_with_others(&path[0], from);
        if let [first, second, ..] = candidates[..] {
            let [first, second] = [first, second].map(|class| self.runtime_name(class));
            return position.semantic(format!("`{}` can mean `{first}` or `{second}`", path[0]));
        }
        let Some(names) = self.names_for(from) else {
            return Ok(());
        };
        let own = &self.packages.names[names.package.0];
        let packages = || [own].into_iter().chain(&names.packages);
        let single = names.single.get(&*path[0]);
        let failure = match single {
            Some((_, path)) => self.packages.failure_in(path),
            None => {
                let mut failures = packages();
                failures.find_map(|package| self.packages.failure(package, &path[0]))
            }
        };
        let mut hidden = single.and_then(|(class, _)| *class);
        if single.is_none() {
            hidden = packages().find_map(|package| {
                let package = self.packages.index_of(package)?;
                self.packages.class(package, &path[0])
            });
        }
        let hidden = hidden.or_else(|| Some(self.in_packages(path)?.0));
        let failure = failure.or_else(|| self.packages.failure_in(path));
        let problem = hidden.and_then(|class| self.list[class.0].problem.as_ref());
        if let Some(problem) = problem.or(failure) {
            return report(problem);
        }
        match hidden.filter(|&class| !self.can_use_class(class, from)) {
            Some(class) => position.semantic(format!(
                "class `{}` is not public",
                self.runtime_name(class)
            )),
            None => Ok(()),
        }
    }

    /// Checks that annotations exist. They have no effect, but their names could be misspelled.
    pub(crate) fn check_annotations(&self, file: &ast::File) -> Result<()> {
        if file.is_dependency {
            return Ok(());
        }
        for (position, path) in &file.annotations {
            // It can be declared within any class around it.
            let classes = || {
                (0..self.list.len()).map(ClassIndex).filter(|class| {
                    let info = &self.list[class.0];
                    !info.is_library && info.source.position.file == position.file
                })
            };
            let is_found = classes().any(|from| {
                let found = self.find_path(path, from);
                found.is_some_and(|(_, count)| count == path.len())
            });
            if is_found {
                continue;
            }
            if let Some(from) = classes().next() {
                self.explain(*position, path, from)?;
            }
            let name = path.join(".");
            return position.unsupported(format!("the annotation `@{name}`"));
        }
        Ok(())
    }

    // Access

    /// Whether code in class `from` can use a class of this name at all.
    pub(crate) fn can_use_class(&self, class: ClassIndex, from: ClassIndex) -> bool {
        let info = &self.list[class.0];
        info.problem.is_none()
            && (info.source.is_in_method()
                || self.can_access(info.source.access, info.outer.unwrap_or(class), from))
    }

    /// Whether code in class `from` can use what class `declaring` declares.
    pub(crate) fn can_access(
        &self,
        access: Access,
        declaring: ClassIndex,
        from: ClassIndex,
    ) -> bool {
        // The library does not say everything as precisely as Java's.
        let has_library = [declaring, from].map(|class| self.list[class.0].is_library);
        match access {
            Access::Public => true,
            Access::Private => self.outermost(declaring) == self.outermost(from),
            _ if has_library.contains(&true) => true,
            Access::Package => self.is_same_package(declaring, from),
            Access::Protected => {
                self.is_same_package(declaring, from)
                    || self.heirs_around(from, declaring).next().is_some()
            }
        }
    }

    /// Whether code in class `from` can use a member through a value of class `through`. From
    /// other packages, protected members belong to objects of the class that inherits them.
    pub(crate) fn can_access_through(
        &self,
        access: Access,
        declaring: ClassIndex,
        through: ClassIndex,
        from: ClassIndex,
    ) -> bool {
        self.can_access(access, declaring, from)
            && (access != Access::Protected
                || self.list[declaring.0].is_library
                || self.list[from.0].is_library
                || self.is_same_package(declaring, from)
                || self
                    .heirs_around(from, declaring)
                    .any(|heir| self.extends(through, heir)))
    }

    /// The classes around code, including its own, that extend another one.
    fn heirs_around(
        &self,
        from: ClassIndex,
        other: ClassIndex,
    ) -> impl Iterator<Item = ClassIndex> {
        std::iter::successors(Some(from), |class| self.list[class.0].outer)
            .filter(move |&class| self.extends(class, other))
    }

    /// Like [`is_subclass`](Self::is_subclass), but also while supertypes are being collected.
    fn extends(&self, class: ClassIndex, other: ClassIndex) -> bool {
        let mut classes = vec![class];
        let mut next = 0;
        while let Some(&class) = classes.get(next) {
            if class == other {
                return true;
            }
            let info = &self.list[class.0];
            for &supertype in info.superclass.iter().chain(&info.interfaces) {
                if !classes.contains(&supertype) {
                    classes.push(supertype);
                }
            }
            next += 1;
        }
        false
    }

    /// Whether subclasses in the package of `class` inherit what `declaring` declares.
    pub(crate) fn is_inherited(
        &self,
        access: Access,
        declaring: ClassIndex,
        class: ClassIndex,
    ) -> bool {
        match access {
            Access::Private => false,
            Access::Package => {
                self.list[declaring.0].is_library || self.is_same_package(declaring, class)
            }
            _ => true,
        }
    }

    /// Whether a class has a method of a name that code there can use by its name alone.
    pub(crate) fn has_method(&self, class: ClassIndex, name: &str) -> bool {
        let mut methods = self.methods(class, name).into_iter();
        methods.any(|method| {
            method.0 == class || self.is_inherited(self.method(method).access, method.0, class)
        })
    }

    /// Checks that a method does not have the name and parameters of one from another package
    /// that it cannot override. Both would exist side by side.
    pub(crate) fn check_separate_method(
        &self,
        position: Position,
        method: &Method<'_>,
        (inherited, declaring): (&Method<'_>, ClassIndex),
        class: ClassIndex,
    ) -> Result<()> {
        if method.is_static
            || inherited.access != Access::Package
            || self.is_inherited(inherited.access, declaring, class)
        {
            return Ok(());
        }
        let name = &self.list[declaring.0].name;
        if inherited.is_abstract {
            return position.semantic(format!(
                "method `{}` cannot implement the one in `{name}`, which is only visible in its package",
                method.name
            ));
        }
        position.unsupported(format!(
            "a method `{}` beside the one in `{name}`, which is only visible in its package",
            method.name
        ))
    }
}
