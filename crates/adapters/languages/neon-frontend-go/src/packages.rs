//! What programs can use from imported packages. Functions and types are part of the library,
//! where the name of the package is in front of theirs.

use crate::ast;
use crate::check::{Checker, Entity, Result};
use crate::error::Position;
use crate::types::{GoType, Value};

/// The packages that exist, though most of them only in part.
const PACKAGES: &[&str] = &["errors", "fmt", "runtime", "time"];

/// The constants of the type `time.Duration`, in nanoseconds.
const DURATIONS: &[(&str, i64)] = &[
    ("timeNanosecond", 1),
    ("timeMicrosecond", 1_000),
    ("timeMillisecond", 1_000_000),
    ("timeSecond", 1_000_000_000),
    ("timeMinute", 60_000_000_000),
    ("timeHour", 3_600_000_000_000),
];

/// Finds a package by the path of an import.
pub(crate) fn find(path: &str) -> Option<&'static str> {
    PACKAGES.iter().find(|&&package| package == path).copied()
}

impl Checker<'_> {
    /// Returns the name in the library of a function or constant of an imported package, if the
    /// expression is one.
    pub(crate) fn package_member(&mut self, source: &ast::Expression) -> Result<Option<String>> {
        match &source.kind {
            ast::ExpressionKind::Group(inner) => self.package_member(inner),
            ast::ExpressionKind::Select(package, name) => match &package.kind {
                ast::ExpressionKind::Name(text) => match self.lookup(text) {
                    Some(Entity::Package(index, package)) => {
                        self.used_imports[index] = true;
                        Ok(Some(format!("{package}{name}")))
                    }
                    Some(_) => Ok(None),
                    None => self.unknown(text, package.position),
                },
                _ => Ok(None),
            },
            _ => Ok(None),
        }
    }

    /// Returns a function of an imported package, given its name in the library.
    pub(crate) fn package_function(&mut self, position: Position, name: &str) -> Result<usize> {
        if self.is_in_library(name) {
            return self.library_function(name);
        }
        let mut packages = PACKAGES.iter();
        let package = packages.find(|&&package| name.starts_with(package));
        let (package, name) = name.split_at(package.map_or(0, |package| package.len()));
        if self.has_package_type(package, name) {
            return position.semantic(format!("{package}.{name} (type) is not an expression"));
        }
        position.unsupported(format!("`{package}.{name}`"))
    }

    /// Returns a constant of an imported package, given its name in the library.
    pub(crate) fn constant_of_package(&mut self, name: &str) -> Result<Option<(GoType, Value)>> {
        let mut durations = DURATIONS.iter();
        let Some(&(_, value)) = durations.find(|(other, _)| *other == name) else {
            return Ok(None);
        };
        let ty = self.library_type("time_Duration")?;
        Ok(Some((ty, Value::Number(value.into()))))
    }

    /// Whether programs can use a type of a package.
    fn has_package_type(&self, package: &str, name: &str) -> bool {
        let full = format!("{package}_{name}");
        name.starts_with(char::is_uppercase)
            && self.library.types.iter().any(|spec| spec.name.text == full)
    }

    /// Returns a type of an imported package if the names are those of one.
    pub(crate) fn type_of_package(&mut self, package: &str, name: &str) -> Result<Option<GoType>> {
        let Some(Entity::Package(index, package)) = self.lookup(package) else {
            return Ok(None);
        };
        if !self.has_package_type(package, name) {
            return Ok(None);
        }
        self.used_imports[index] = true;
        self.library_type(&format!("{package}_{name}")).map(Some)
    }

    /// Returns the type that a name with a package in front stands for.
    pub(crate) fn qualified_type(
        &mut self,
        position: Position,
        package: &str,
        name: &str,
    ) -> Result<GoType> {
        if let Some(ty) = self.type_of_package(package, name)? {
            return Ok(ty);
        }
        match self.lookup(package) {
            Some(Entity::Package(_, known)) => {
                let member = format!("{known}{name}");
                if self.is_in_library(&member) || self.constant_of_package(&member)?.is_some() {
                    position.semantic(format!("{package}.{name} is not a type"))
                } else {
                    position.unsupported(format!("`{known}.{name}`"))
                }
            }
            Some(_) => position.semantic(format!("{package}.{name} is not a type")),
            None => self.unknown(package, position),
        }
    }
}
