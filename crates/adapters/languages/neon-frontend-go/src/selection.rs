//! Finds fields and methods by their names, also those of embedded fields.

use std::collections::HashSet;

use crate::check::{Checker, Result};
use crate::error::Position;
use crate::types::GoType;

/// A step from a structure, or a pointer to one, to a field.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Step {
    pub(crate) field: usize,
}

/// What a name after a dot means.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Found {
    /// The field that the path ends with.
    Field,
    /// A method of what the path ends with, by its position in [`Checker::functions`].
    Method(usize),
    /// A method of the interface that the path ends with, by its position there.
    Dynamic(usize),
}

#[derive(Debug, Clone)]
pub(crate) struct Selection {
    pub(crate) path: Vec<Step>,
    pub(crate) found: Found,
    /// Whether the path leads through a pointer, including where it begins.
    pub(crate) has_pointer: bool,
}

/// Why there is no selection.
pub(crate) enum Missing {
    Unknown,
    Ambiguous,
}

/// A type whose fields and methods are looked at.
struct Candidate {
    path: Vec<Step>,
    ty: GoType,
    has_pointer: bool,
    /// Whether several fields at the same depth have this type.
    is_repeated: bool,
}

impl Checker<'_> {
    pub(crate) fn selection(
        &mut self,
        position: Position,
        ty: GoType,
        name: &str,
    ) -> Result<Selection> {
        self.find(ty, name).or_else(|missing| {
            let ty = self.types.name(ty);
            position.semantic(match missing {
                Missing::Unknown => {
                    format!("{name} undefined (type {ty} has no field or method {name})")
                }
                Missing::Ambiguous => format!("ambiguous selector {name} of type {ty}"),
            })
        })
    }

    pub(crate) fn find(&self, ty: GoType, name: &str) -> std::result::Result<Selection, Missing> {
        // Pointers that have a name of their own have no methods.
        let is_named_pointer = ty.has_name() && self.types.target(ty).is_some();
        let mut level = vec![Candidate {
            path: Vec::new(),
            ty,
            has_pointer: false,
            is_repeated: false,
        }];
        let mut seen = HashSet::new();
        while !level.is_empty() {
            let mut all = Vec::new();
            let mut next: Vec<Candidate> = Vec::new();
            for candidate in level {
                let target = self.types.target(candidate.ty);
                let ty = target.unwrap_or(candidate.ty);
                let has_pointer = candidate.has_pointer || target.is_some();
                if !seen.insert(ty) {
                    continue;
                }
                let mut add = |path, found| {
                    let selection = Selection {
                        path,
                        found,
                        has_pointer,
                    };
                    all.push(selection.clone());
                    if candidate.is_repeated {
                        all.push(selection);
                    }
                };
                let is_first = candidate.path.is_empty();
                if let Some(index) = ty.defined_index()
                    && let Some(&method) = self.methods.get(&(index, name.to_owned()))
                    && !(is_first && is_named_pointer)
                {
                    add(candidate.path.clone(), Found::Method(method));
                }
                let methods = match candidate.ty {
                    GoType::Parameter(_) => self.types.method_set(candidate.ty),
                    _ => self.types.method_set(ty).filter(|_| target.is_none()),
                };
                let methods = methods.unwrap_or_default();
                if let Some(method) = methods.iter().position(|method| method.name == name) {
                    add(candidate.path.clone(), Found::Dynamic(method));
                }
                // Generic code cannot use the fields of types that it leaves open.
                let is_open = matches!(candidate.ty, GoType::Parameter(_));
                let fields = self.types.fields(ty).filter(|_| !is_open);
                let fields = fields.unwrap_or_default();
                for (index, field) in fields.iter().enumerate() {
                    let mut path = candidate.path.clone();
                    path.push(Step { field: index });
                    if field.name == name {
                        add(path, Found::Field);
                    } else if field.is_embedded {
                        let ty = self.types.target(field.ty).unwrap_or(field.ty);
                        let same = next
                            .iter_mut()
                            .find(|other| self.types.target(other.ty).unwrap_or(other.ty) == ty);
                        match same {
                            Some(same) => same.is_repeated = true,
                            None => next.push(Candidate {
                                path,
                                ty: field.ty,
                                has_pointer,
                                is_repeated: candidate.is_repeated,
                            }),
                        }
                    }
                }
            }
            match all.len() {
                0 => level = next,
                1 => return all.pop().ok_or(Missing::Unknown),
                _ => return Err(Missing::Ambiguous),
            }
        }
        Err(Missing::Unknown)
    }

    /// Returns a method without parameters that returns a string, if any value of the type has
    /// it, even without being a variable.
    pub(crate) fn text_method(&self, ty: GoType, name: &str) -> Option<Selection> {
        let selection = self.find(ty, name).ok()?;
        let signature = match selection.found {
            Found::Method(method) => &self.functions[method],
            Found::Dynamic(method) => {
                &self.types.method_set(self.holder(ty, &selection))?[method].signature
            }
            Found::Field => return None,
        };
        let returns_text = signature.parameters.is_empty() && signature.results == [GoType::String];
        let needs_pointer = match selection.found {
            Found::Method(method) => self.needs_pointer(method),
            _ => false,
        };
        let is_usable = selection.has_pointer || !needs_pointer;
        (returns_text && is_usable).then_some(selection)
    }

    /// Whether the receiver of a method is a pointer.
    pub(crate) fn needs_pointer(&self, method: usize) -> bool {
        let receiver = self.receivers.get(&method);
        receiver.is_some_and(|&ty| self.types.target(ty).is_some())
    }
}
