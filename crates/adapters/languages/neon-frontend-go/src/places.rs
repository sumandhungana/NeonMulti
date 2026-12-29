//! Where values are: variables, elements, fields and what pointers refer to.

use neon_abi::runtime;
use neon_hir as hir;
use neon_hir::{ExpressionKind, GlobalIndex, LocalId};
use neon_nir::{IntPredicate, Type};

use crate::ast;
use crate::check::{Checker, Entity, Result};
use crate::error::Position;
use crate::helpers::{Helper, assign};
use crate::lists::{
    Start, add, check_bound, compare, field_index, int, local, make, null, statement,
};
use crate::selection::{Found, Step};
use crate::types::{GoType, Target};
use crate::values::{Operand, OperandKind};

/// Somewhere to store a value.
#[derive(Clone)]
pub(crate) enum Place {
    Blank,
    /// The variables for the parts of a value.
    Variable(LocalId, GoType),
    /// The global variables for the parts of a value, which is not a structure.
    Global(GlobalIndex, GoType),
    /// An element whose index has not been compared to the length yet. No part has effects.
    Element(Box<ElementPlace>),
    /// A structure that is an object, or something in it.
    Object(Box<ObjectPlace>),
    /// What a pointer refers to, which is neither a structure nor an array. The pointer has no
    /// effects and has not been compared to `nil` yet.
    Pointee(Position, hir::Expression, GoType),
    /// A variable in an object of its own.
    Boxed(hir::Expression, GoType),
    /// An entry of a map: the type of the map, the map, and the parts of the key. None has effects.
    Entry(Position, GoType, hir::Expression, Vec<hir::Expression>),
}

#[derive(Clone)]
pub(crate) struct ElementPlace {
    pub(crate) position: Position,
    pub(crate) array: hir::Expression,
    pub(crate) start: hir::Expression,
    pub(crate) length: hir::Expression,
    pub(crate) index: hir::Expression,
    pub(crate) is_unsigned: bool,
    pub(crate) ty: GoType,
}

#[derive(Clone)]
pub(crate) struct ObjectPlace {
    position: Position,
    base: Base,
    /// The type of the structure that the path begins with.
    ty: GoType,
    /// The fields that lead to the place, none of which is a pointer except the last.
    path: Vec<usize>,
}

/// The object of a structure.
#[derive(Clone)]
enum Base {
    /// A reference without effects.
    Known(hir::Expression),
    /// The same, but it can be null.
    Pointer(hir::Expression),
    Element(Box<ElementPlace>),
}

/// An object, or the values of a field in one.
enum Inner {
    Object(hir::Expression),
    /// The object, the position of its structure, and those of the field and its first value.
    Field(hir::Expression, usize, usize, usize),
}

/// What an expression refers to.
pub(crate) enum Located {
    Place(Place),
    /// A value that does not belong to a variable.
    Value(Operand),
}

impl Checker<'_> {
    /// The type of the values that can be stored, or `None` for any.
    pub(crate) fn place_type(&self, place: &Place) -> Option<GoType> {
        match place {
            Place::Blank => None,
            Place::Variable(_, ty)
            | Place::Global(_, ty)
            | Place::Pointee(_, _, ty)
            | Place::Boxed(_, ty) => Some(*ty),
            Place::Element(element) => Some(element.ty),
            Place::Entry(_, ty, ..) => self.types.entry(*ty).map(|(_, value)| value),
            Place::Object(object) => {
                let mut ty = object.ty;
                for &field in &object.path {
                    ty = self.types.fields(ty)?[field].ty;
                }
                Some(ty)
            }
        }
    }

    /// Finds out where an assignment stores its value. That does not count as using a variable,
    /// unless its old value is used as well.
    pub(crate) fn place(
        &mut self,
        target: &ast::Expression,
        is_used: bool,
        output: &mut Vec<hir::Statement>,
    ) -> Result<Place> {
        let position = target.position;
        match &target.kind {
            ast::ExpressionKind::Group(inner) => self.place(inner, is_used, output),
            ast::ExpressionKind::Name(name) if name == "_" && !is_used => Ok(Place::Blank),
            ast::ExpressionKind::Name(name) => match self.lookup(name) {
                Some(Entity::Variable(local, ty)) => {
                    if is_used {
                        self.mark_used(local);
                    }
                    Ok(Place::Variable(local, ty))
                }
                Some(Entity::Boxed(id, ty)) => {
                    if is_used {
                        self.mark_used(id);
                    }
                    Ok(self.boxed_place(id, ty))
                }
                Some(Entity::PackageVariable(index)) => {
                    let (ty, global) = self.used_package_variable(index, position)?;
                    if self.types.fields(ty).is_none() {
                        return Ok(Place::Global(global, ty));
                    }
                    let object = self.held_type(ty);
                    let object = make(object, ExpressionKind::Global(global));
                    let object = self.keep(object, output);
                    Ok(known_object(object, ty))
                }
                Some(_) => position.semantic(format!("cannot assign to {name}")),
                None => self.unknown(name, position),
            },
            ast::ExpressionKind::Index(list, key)
                if {
                    let list = self.expression(list)?;
                    self.types.entry(list.ty).is_some()
                } =>
            {
                let map = self.expression(list)?;
                self.entry_place(position, map, key, output)
            }
            _ => match self.located(target, output)? {
                Located::Place(place) => Ok(place),
                Located::Value(value) => {
                    let ty = self.types.name(value.ty);
                    position.semantic(format!("cannot assign to a value of type {ty}"))
                }
            },
        }
    }

    pub(crate) fn boxed_place(&mut self, id: LocalId, ty: GoType) -> Place {
        let ty_of_box = self.box_type(ty);
        let object = local(id, ty_of_box);
        if self.types.fields(ty).is_some() {
            known_object(object, ty)
        } else {
            Place::Boxed(object, ty)
        }
    }

    /// The type of the object for a variable that something refers to.
    pub(crate) fn box_type(&mut self, ty: GoType) -> Type {
        if self.types.is_compound(ty) {
            self.types.pointer_type(ty)
        } else {
            Type::Ref(self.types.pointer_object(ty, Target::Variable))
        }
    }

    /// The type of the only field for a value in an object.
    fn held_type(&mut self, ty: GoType) -> Type {
        self.types.held(ty).first().copied().unwrap_or(Type::Ptr)
    }

    /// Finds the place that an expression refers to, or its value if that has none. This counts
    /// as using variables.
    pub(crate) fn located(
        &mut self,
        source: &ast::Expression,
        output: &mut Vec<hir::Statement>,
    ) -> Result<Located> {
        self.nested(source.position, |checker| {
            checker.located_kind(source, output)
        })
    }

    fn located_kind(
        &mut self,
        source: &ast::Expression,
        output: &mut Vec<hir::Statement>,
    ) -> Result<Located> {
        let position = source.position;
        match &source.kind {
            ast::ExpressionKind::Group(inner) => return self.located(inner, output),
            ast::ExpressionKind::Name(name) => {
                if name != "_"
                    && let Some(
                        Entity::Variable(..) | Entity::Boxed(..) | Entity::PackageVariable(_),
                    ) = self.lookup(name)
                {
                    return self.place(source, true, output).map(Located::Place);
                }
            }
            ast::ExpressionKind::Index(list, index) if self.generic_function(source)?.is_none() => {
                let list = self.expression(list)?;
                let list = self.follow_array(list, output);
                let ty = list.ty;
                if self.types.entry(ty).is_some() {
                    let value = self.map_index(position, list, index)?.swap_remove(0);
                    return Ok(Located::Value(value));
                }
                let is_place = match self.types.underlying(ty) {
                    GoType::Slice(_) => true,
                    GoType::Array(_) => list.is_addressable,
                    _ => false,
                };
                if !is_place {
                    let value = self.index_value(position, list, index)?;
                    return Ok(Located::Value(value));
                }
                let element = self.types.element(ty).unwrap_or(ty);
                let parts = self.parts_of(list);
                let parts = self.settle(parts, output);
                let index = self.index(index, self.types.length(ty))?;
                let value = self.keep(index.value, output);
                let (array, start, length) = self.extent(ty, parts);
                let place = Place::Element(Box::new(ElementPlace {
                    position,
                    array,
                    start,
                    length,
                    index: value,
                    is_unsigned: index.is_unsigned,
                    ty: element,
                }));
                return Ok(Located::Place(place));
            }
            ast::ExpressionKind::Dereference(pointer) => {
                let pointer = self.expression(pointer)?;
                return self.pointee(position, pointer, output).map(Located::Place);
            }
            ast::ExpressionKind::Select(base, name)
                if self.format_function(source)?.is_none() && self.as_type(base)?.is_none() =>
            {
                let base = self.located(base, output)?;
                let ty = self.located_type(&base);
                let selection = self.selection(position, ty, name)?;
                if let Found::Field = selection.found {
                    return self.follow(position, base, &selection.path, output);
                }
            }
            _ => {}
        }
        self.expression(source).map(Located::Value)
    }

    pub(crate) fn located_type(&self, located: &Located) -> GoType {
        match located {
            Located::Place(place) => self.place_type(place).unwrap_or(GoType::Nil),
            Located::Value(value) => value.ty,
        }
    }

    /// Returns the place that a pointer refers to.
    pub(crate) fn pointee(
        &mut self,
        position: Position,
        pointer: Operand,
        output: &mut Vec<hir::Statement>,
    ) -> Result<Place> {
        let Some(target) = self.types.target(pointer.ty) else {
            let ty = self.types.name(pointer.ty);
            return position.semantic(format!("cannot indirect a value of type {ty}"));
        };
        let parts = self.parts_of(pointer);
        let pointer = self.keep(parts.into_iter().next().unwrap_or_else(|| int(0)), output);
        if self.types.fields(target).is_some() {
            return Ok(Place::Object(Box::new(ObjectPlace {
                position,
                base: Base::Pointer(pointer),
                ty: target,
                path: Vec::new(),
            })));
        }
        Ok(Place::Pointee(position, pointer, target))
    }

    /// Goes from a structure, or a pointer to one, to a field.
    pub(crate) fn follow(
        &mut self,
        position: Position,
        mut base: Located,
        path: &[Step],
        output: &mut Vec<hir::Statement>,
    ) -> Result<Located> {
        for step in path {
            if self.types.target(self.located_type(&base)).is_some() {
                let pointer = self.located_value(base, output);
                base = Located::Place(self.pointee(position, pointer, output)?);
            }
            base = match base {
                Located::Place(place) => {
                    Located::Place(self.field_place(position, place, step.field, output))
                }
                Located::Value(value) => {
                    let mut value = self.field_value(value, step.field);
                    value.position = position;
                    Located::Value(value)
                }
            };
        }
        Ok(base)
    }

    pub(crate) fn located_value(
        &mut self,
        located: Located,
        output: &mut Vec<hir::Statement>,
    ) -> Operand {
        match located {
            Located::Place(place) => self.load(&place, output),
            Located::Value(value) => value,
        }
    }

    fn field_place(
        &mut self,
        position: Position,
        place: Place,
        field: usize,
        output: &mut Vec<hir::Statement>,
    ) -> Place {
        let ty = self.place_type(&place).unwrap_or(GoType::Nil);
        let object = |base, ty| {
            Place::Object(Box::new(ObjectPlace {
                position,
                base,
                ty,
                path: vec![field],
            }))
        };
        match place {
            Place::Variable(first, _) => {
                let fields = self.types.fields(ty).unwrap_or_default();
                let before = fields[..field].iter();
                let before: usize = before.map(|field| self.types.parts_count(field.ty)).sum();
                Place::Variable(LocalId(first.0 + before), fields[field].ty)
            }
            Place::Element(element) => object(Base::Element(element), ty),
            Place::Object(mut place) => {
                place.path.push(field);
                Place::Object(place)
            }
            // These never hold structures.
            other => {
                let value = self.load(&other, output);
                let value = self.parts_of(value).into_iter().next();
                object(Base::Known(value.unwrap_or_else(|| int(0))), ty)
            }
        }
    }

    /// Compares the index of a place with the length, and returns the element.
    fn checked(&mut self, place: &ElementPlace, output: &mut Vec<hir::Statement>) -> Start {
        check_bound(
            self,
            place.position,
            runtime::GO_INDEX,
            (&place.index, place.is_unsigned),
            &place.length,
            output,
        );
        let index = add(place.start.clone(), place.index.clone());
        let index = self.settle(vec![index], output).swap_remove(0);
        (place.array.clone(), index)
    }

    /// Ends the program if a reference without effects is null.
    pub(crate) fn check_pointer(
        &self,
        position: Position,
        pointer: &hir::Expression,
        output: &mut Vec<hir::Statement>,
    ) {
        let nil = null(pointer.ty.unwrap_or(Type::Ptr));
        output.push(hir::Statement::If {
            condition: compare(IntPredicate::Eq, pointer.clone(), nil),
            then_body: self.panic_with(
                position,
                "runtime error: invalid memory address or nil pointer dereference",
            ),
            else_body: Vec::new(),
        });
    }

    /// Finds the object that a place is in, and checks everything on the way.
    fn inside(&mut self, place: &ObjectPlace, output: &mut Vec<hir::Statement>) -> Inner {
        let mut object = match &place.base {
            Base::Known(object) => object.clone(),
            Base::Pointer(pointer) => {
                self.check_pointer(place.position, pointer, output);
                pointer.clone()
            }
            Base::Element(element) => {
                let (array, index) = self.checked(element, output);
                self.inner(array, index, element.ty, output)
            }
        };
        let mut ty = place.ty;
        for &field in &place.path {
            let (structure, start) = self.types.field_start(ty, field);
            ty = self.types.fields(ty).map_or(ty, |fields| fields[field].ty);
            if self.types.fields(ty).is_none() {
                return Inner::Field(object, structure, field, start);
            }
            let held = self.held_type(ty);
            let get = ExpressionKind::GetField(Box::new(object), field_index(start));
            object = self.keep(make(held, get), output);
        }
        Inner::Object(object)
    }

    /// Returns the value at a place.
    pub(crate) fn load(&mut self, place: &Place, output: &mut Vec<hir::Statement>) -> Operand {
        let ty = self.place_type(place).unwrap_or(GoType::Nil);
        let parts = match place {
            Place::Blank => Vec::new(),
            Place::Variable(local, ty) => self.local_parts(*local, *ty),
            Place::Global(global, ty) => self.global_parts(*global, *ty),
            Place::Element(element) => {
                let (array, index) = self.checked(element, output);
                if self.types.fields(ty).is_some() {
                    let object = self.inner(array, index, ty, output);
                    return object_operand(ty, object);
                }
                self.element(array, index, ty, output)
            }
            Place::Object(object) => match self.inside(object, output) {
                Inner::Object(object) => return object_operand(ty, object),
                Inner::Field(object, _, _, start) => self.read_fields(&object, start, ty, output),
            },
            Place::Pointee(position, pointer, _) => {
                self.check_pointer(*position, pointer, output);
                if self.types.is_compound(ty) {
                    vec![pointer.clone()]
                } else {
                    self.load_pointer(pointer.clone(), ty, output)
                }
            }
            Place::Boxed(object, _) => self.read_fields(object, 0, ty, output),
            Place::Entry(position, ty, map, key) => {
                return match self.load_entry(*position, *ty, map, key) {
                    Ok(value) => value,
                    Err(_) => self.open_result(*position, *ty),
                };
            }
        };
        Operand {
            is_addressable: true,
            ..self.operand(ty, parts)
        }
    }

    /// Reads a value that is not a structure from fields of an object.
    pub(crate) fn read_fields(
        &mut self,
        object: &hir::Expression,
        start: usize,
        ty: GoType,
        output: &mut Vec<hir::Statement>,
    ) -> Vec<hir::Expression> {
        let types = self.types.parts(ty).into_iter().enumerate();
        let mut parts = Vec::new();
        for (index, ty) in types {
            let field = field_index(start + index);
            let get = ExpressionKind::GetField(Box::new(object.clone()), field);
            parts.push(self.keep(make(ty, get), output));
        }
        parts
    }

    pub(crate) fn write_fields(
        object: &hir::Expression,
        start: usize,
        parts: Vec<hir::Expression>,
        output: &mut Vec<hir::Statement>,
    ) {
        for (index, part) in parts.into_iter().enumerate() {
            let ty = part.ty.unwrap_or(Type::I64);
            let object = Box::new(object.clone());
            let set = ExpressionKind::SetField(object, field_index(start + index), Box::new(part));
            output.push(hir::Statement::Expression(make(ty, set)));
        }
    }

    /// Stores a value whose type is that of the place, if that has one.
    pub(crate) fn store(
        &mut self,
        place: Place,
        parts: Vec<hir::Expression>,
        output: &mut Vec<hir::Statement>,
    ) {
        let ty = self.place_type(&place).unwrap_or(GoType::Nil);
        match place {
            Place::Blank => output.extend(parts.into_iter().map(hir::Statement::Expression)),
            Place::Variable(first, ty) => {
                if parts.len() == 1 && !self.types.is_compound(ty) {
                    output.extend(parts.into_iter().map(|part| assign(first, part)));
                    return;
                }
                let mut parts = self.settle(parts, output).into_iter();
                let mut next = first.0;
                for leaf in self.types.leaves(ty) {
                    let count = self.types.parts_count(leaf);
                    let parts: Vec<_> = parts.by_ref().take(count).collect();
                    if self.types.length(leaf).is_some() {
                        let target = self.local_parts(LocalId(next), leaf);
                        self.overwrite(leaf, target, parts, output);
                        next += count;
                        continue;
                    }
                    for part in parts {
                        output.push(assign(LocalId(next), part));
                        next += 1;
                    }
                }
            }
            Place::Global(first, ty) => self.store_global(first, ty, parts, output),
            Place::Element(place) => {
                let parts = self.settle(parts, output);
                let start = self.checked(&place, output);
                self.store_element(start, place.ty, parts, false, output);
            }
            Place::Object(place) => {
                let parts = self.settle(parts, output);
                match self.inside(&place, output) {
                    Inner::Object(object) => self.store_object(&object, ty, parts, output),
                    Inner::Field(object, _, _, start) => {
                        self.store_field(&object, start, ty, parts, output);
                    }
                }
            }
            Place::Pointee(position, pointer, _) => {
                let parts = self.settle(parts, output);
                self.check_pointer(position, &pointer, output);
                if self.types.is_compound(ty) {
                    self.overwrite(ty, vec![pointer], parts, output);
                    return;
                }
                let mut arguments = vec![pointer];
                arguments.extend(parts);
                let store = self.helper(Helper::Store(self.types.underlying(ty)));
                output.push(statement(ExpressionKind::Call(store, arguments)));
            }
            Place::Boxed(object, _) => {
                let parts = self.settle(parts, output);
                Self::write_fields(&object, 0, parts, output);
            }
            Place::Entry(position, ty, map, key) => {
                let parts = self.settle(parts, output);
                // The library has the function, since the type exists.
                let _ = self.store_entry(position, ty, (map, key), parts, output);
            }
        }
    }

    /// Stores a value that is not a structure in fields of an object. An array stays the same
    /// object, since slices and pointers can refer to it.
    fn store_field(
        &mut self,
        object: &hir::Expression,
        start: usize,
        ty: GoType,
        parts: Vec<hir::Expression>,
        output: &mut Vec<hir::Statement>,
    ) {
        if self.types.length(ty).is_some() {
            let target = self.read_fields(object, start, ty, output);
            self.overwrite(ty, target, parts, output);
        } else {
            Self::write_fields(object, start, parts, output);
        }
    }

    pub(crate) fn store_global(
        &mut self,
        first: GlobalIndex,
        ty: GoType,
        parts: Vec<hir::Expression>,
        output: &mut Vec<hir::Statement>,
    ) {
        if self.types.fields(ty).is_some() {
            let parts = self.settle(parts, output);
            let object = make(self.held_type(ty), ExpressionKind::Global(first));
            let object = self.keep(object, output);
            self.store_object(&object, ty, parts, output);
            return;
        }
        if self.types.length(ty).is_some() {
            let target = self.global_parts(first, ty);
            self.overwrite(ty, target, parts, output);
            return;
        }
        for (index, part) in parts.into_iter().enumerate() {
            let global = GlobalIndex(first.0 + index);
            let ty = part.ty;
            let kind = ExpressionKind::AssignGlobal(global, Box::new(part));
            output.push(hir::Statement::Expression(hir::Expression {
                ty,
                kind,
                location: None,
            }));
        }
    }

    /// Changes the elements of an array, since slices can refer to it.
    fn overwrite(
        &mut self,
        ty: GoType,
        target: Vec<hir::Expression>,
        source: Vec<hir::Expression>,
        output: &mut Vec<hir::Statement>,
    ) {
        let source = self.settle(source, output).swap_remove(0);
        let target = self.settle(target, output).swap_remove(0);
        let element = self.types.element(ty).unwrap_or(GoType::Uint8);
        let length = self.types.length(ty).unwrap_or(0);
        self.move_elements(
            element,
            (target, int(0)),
            (source, int(0)),
            int(length),
            output,
        );
    }

    // Structures

    fn field_types(&self, ty: GoType) -> Vec<GoType> {
        let fields = self.types.fields(ty).unwrap_or_default();
        fields.iter().map(|field| field.ty).collect()
    }

    /// Reads all parts of a structure from its object, which must have no effects.
    pub(crate) fn object_parts(
        &mut self,
        object: &hir::Expression,
        ty: GoType,
        output: &mut Vec<hir::Statement>,
    ) -> Vec<hir::Expression> {
        let types = self.field_types(ty);
        if types.is_empty() {
            return self.zero(ty);
        }
        let mut parts = Vec::new();
        for (field, field_ty) in types.into_iter().enumerate() {
            let (_, start) = self.types.field_start(ty, field);
            if self.types.fields(field_ty).is_some() {
                let inner = self.inner_object(object, start, field_ty, output);
                parts.extend(self.object_parts(&inner, field_ty, output));
            } else {
                parts.extend(self.read_fields(object, start, field_ty, output));
            }
        }
        parts
    }

    /// Reads a structure in another one.
    pub(crate) fn inner_object(
        &mut self,
        object: &hir::Expression,
        start: usize,
        ty: GoType,
        output: &mut Vec<hir::Statement>,
    ) -> hir::Expression {
        let get = ExpressionKind::GetField(Box::new(object.clone()), field_index(start));
        let held = self.held_type(ty);
        self.keep(make(held, get), output)
    }

    /// Stores all parts of a structure in an object. No operand may have effects.
    pub(crate) fn store_object(
        &mut self,
        object: &hir::Expression,
        ty: GoType,
        parts: Vec<hir::Expression>,
        output: &mut Vec<hir::Statement>,
    ) {
        let mut parts = parts.into_iter();
        for (field, field_ty) in self.field_types(ty).into_iter().enumerate() {
            let (_, start) = self.types.field_start(ty, field);
            let count = self.types.parts_count(field_ty);
            let parts = parts.by_ref().take(count).collect();
            if self.types.fields(field_ty).is_some() {
                let inner = self.inner_object(object, start, field_ty, output);
                self.store_object(&inner, field_ty, parts, output);
            } else {
                self.store_field(object, start, field_ty, parts, output);
            }
        }
    }

    /// Creates an object for a structure. The arrays among the parts, which must have no effects,
    /// become its own.
    pub(crate) fn new_object(
        &mut self,
        ty: GoType,
        parts: Vec<hir::Expression>,
        output: &mut Vec<hir::Statement>,
    ) -> hir::Expression {
        let held = self.held_type(ty);
        let kind = match held {
            Type::Ref(object) => ExpressionKind::NewObject(object),
            _ => return int(0),
        };
        let object = self.keep(make(held, kind), output);
        let mut parts = parts.into_iter();
        for (field, field_ty) in self.field_types(ty).into_iter().enumerate() {
            let (_, start) = self.types.field_start(ty, field);
            let count = self.types.parts_count(field_ty);
            let mut parts: Vec<_> = parts.by_ref().take(count).collect();
            if self.types.fields(field_ty).is_some() {
                parts = vec![self.new_object(field_ty, parts, output)];
            }
            Self::write_fields(&object, start, parts, output);
        }
        object
    }

    /// Returns a field of a structure that is a value.
    pub(crate) fn field_value(&mut self, value: Operand, field: usize) -> Operand {
        let ty = value.ty;
        let is_addressable = value.is_addressable;
        let types = self.field_types(ty);
        let field_ty = types[field];
        let mut output = Vec::new();
        let result = match value.kind {
            OperandKind::Object(object) => {
                let object = self.keep(object, &mut output);
                let (_, start) = self.types.field_start(ty, field);
                if self.types.fields(field_ty).is_some() {
                    let inner = self.inner_object(&object, start, field_ty, &mut output);
                    let inner = crate::lists::with_statements(output, inner);
                    return Operand {
                        is_addressable,
                        ..object_operand(field_ty, inner)
                    };
                }
                self.read_fields(&object, start, field_ty, &mut output)
            }
            _ => {
                let before = types[..field].iter();
                let before = before.map(|&ty| self.types.parts_count(ty)).sum();
                let count = self.types.parts_count(field_ty);
                let parts = self.parts_of(value);
                let parts = self.settle(parts, &mut output).into_iter();
                parts.skip(before).take(count).collect()
            }
        };
        let parts = Self::bundle(output, result);
        Operand {
            is_addressable,
            ..self.operand(field_ty, parts)
        }
    }

    // Pointers

    /// Returns a pointer to a place.
    pub(crate) fn address(
        &mut self,
        place: &Place,
        output: &mut Vec<hir::Statement>,
    ) -> hir::Expression {
        let ty = self.place_type(place).unwrap_or(GoType::Nil);
        let pointer_type = self.types.pointer_type(ty);
        let is_compound = self.types.is_compound(ty);
        let object = match place {
            // Entries of maps have no address, which is reported before.
            Place::Blank | Place::Entry(..) => return null(pointer_type),
            Place::Variable(id, _) => {
                if self.types.length(ty).is_some() {
                    return local(*id, pointer_type);
                }
                // The function is checked again with an object for the variable.
                self.needs_object(*id);
                return null(pointer_type);
            }
            Place::Global(global, _) => {
                if is_compound {
                    return make(pointer_type, ExpressionKind::Global(*global));
                }
                self.pointer_to(ty, Target::Global(global.0), Vec::new(), output)
            }
            Place::Element(element) => {
                let (array, index) = self.checked(element, output);
                if is_compound {
                    return self.inner(array, index, ty, output);
                }
                self.pointer_to(ty, Target::Element, vec![array, index], output)
            }
            Place::Object(object) => match self.inside(object, output) {
                Inner::Object(object) => return object,
                Inner::Field(object, structure, field, start) => {
                    if is_compound {
                        return self.read_fields(&object, start, ty, output).swap_remove(0);
                    }
                    let target = Target::Field(structure, field);
                    self.pointer_to(ty, target, vec![object], output)
                }
            },
            Place::Pointee(position, pointer, _) => {
                self.check_pointer(*position, pointer, output);
                return pointer.clone();
            }
            Place::Boxed(object, _) => object.clone(),
        };
        make(pointer_type, ExpressionKind::Cast(Box::new(object)))
    }

    /// Creates the object for a pointer to a value that is neither a structure nor an array.
    fn pointer_to(
        &mut self,
        ty: GoType,
        target: Target,
        fields: Vec<hir::Expression>,
        output: &mut Vec<hir::Statement>,
    ) -> hir::Expression {
        let object = self.types.pointer_object(ty, target);
        let new = make(Type::Ref(object), ExpressionKind::NewObject(object));
        let object = self.keep(new, output);
        Self::write_fields(&object, 0, fields, output);
        object
    }

    /// Creates an object for a value, and returns the reference to it. The parts must have no
    /// effects, and an array must belong to nothing else.
    pub(crate) fn in_object(
        &mut self,
        ty: GoType,
        mut parts: Vec<hir::Expression>,
        output: &mut Vec<hir::Statement>,
    ) -> hir::Expression {
        if self.types.fields(ty).is_some() {
            self.new_object(ty, parts, output)
        } else if self.types.length(ty).is_some() {
            parts.swap_remove(0)
        } else {
            self.pointer_to(ty, Target::Variable, parts, output)
        }
    }

    /// Returns a pointer to a new variable with a value.
    pub(crate) fn new_pointer(&mut self, position: Position, value: Operand) -> Operand {
        let ty = value.ty;
        let mut output = Vec::new();
        let parts = self.by_value(value);
        let parts = self.settle(parts, &mut output);
        let object = self.in_object(ty, parts, &mut output);
        let pointer_type = self.types.pointer_type(ty);
        let pointer = make(pointer_type, ExpressionKind::Cast(Box::new(object)));
        let parts = Self::bundle(output, vec![pointer]);
        let ty = self.types.pointer(ty);
        Operand {
            position,
            ..self.operand(ty, parts)
        }
    }

    /// Reads the value that a pointer refers to, which is neither a structure nor an array.
    fn load_pointer(
        &mut self,
        pointer: hir::Expression,
        ty: GoType,
        output: &mut Vec<hir::Statement>,
    ) -> Vec<hir::Expression> {
        let load = self.helper(Helper::Load(self.types.underlying(ty)));
        let types = self.types.parts(ty);
        let first = make(types[0], ExpressionKind::Call(load, vec![pointer]));
        let mut parts = vec![self.keep(first, output)];
        for (index, &ty) in types.iter().enumerate().skip(1) {
            let global = self.result_global(index, ty);
            parts.push(self.keep(make(ty, ExpressionKind::Global(global)), output));
        }
        parts
    }

    /// The code that reads or writes what a pointer refers to. It is created after everything
    /// else, when all kinds of pointers are known.
    pub(crate) fn access_pointer(&mut self, ty: GoType, is_store: bool) -> Vec<hir::Statement> {
        let pointer_type = self.types.pointer_type(ty);
        let pointer = self.temporary(pointer_type);
        let pointer = local(pointer, pointer_type);
        let types = self.types.parts(ty);
        let parts: Vec<_> = if is_store {
            let locals = types.iter().map(|&ty| local(self.temporary(ty), ty));
            locals.collect()
        } else {
            Vec::new()
        };
        let mut output = Vec::new();
        for (target, object) in self.types.pointer_targets(ty) {
            let mut body = Vec::new();
            let object_type = Type::Ref(object);
            let known = make(object_type, ExpressionKind::Cast(Box::new(pointer.clone())));
            let known = self.keep(known, &mut body);
            let place = match target {
                Target::Variable => Place::Boxed(known, ty),
                Target::Global(global) => Place::Global(GlobalIndex(global), ty),
                Target::Element => {
                    let array = Type::Ref(self.types.array_of(ty));
                    let get = |field| {
                        ExpressionKind::GetField(Box::new(known.clone()), field_index(field))
                    };
                    let array = self.keep(make(array, get(0)), &mut body);
                    let index = self.keep(make(Type::I64, get(1)), &mut body);
                    if is_store {
                        let place = (array, index);
                        self.store_element(place, ty, parts.clone(), false, &mut body);
                    } else {
                        let parts = self.element(array, index, ty, &mut body);
                        self.return_parts(parts, &mut body);
                    }
                    Place::Blank
                }
                Target::Field(structure, field) => {
                    let holder = GoType::Structure(structure);
                    let held = self.held_type(holder);
                    let get = ExpressionKind::GetField(Box::new(known), field_index(0));
                    let object = self.keep(make(held, get), &mut body);
                    Place::Object(Box::new(ObjectPlace {
                        position: Position::LIBRARY,
                        base: Base::Known(object),
                        ty: holder,
                        path: vec![field],
                    }))
                }
            };
            if is_store {
                if !matches!(place, Place::Blank) {
                    self.store(place, parts.clone(), &mut body);
                }
                body.push(hir::Statement::Return(None));
            } else if !matches!(place, Place::Blank) {
                let value = self.load(&place, &mut body);
                let value = self.parts_of(value);
                self.return_parts(value, &mut body);
            }
            let is_target = ExpressionKind::InstanceOf(object, Box::new(pointer.clone()));
            output.push(hir::Statement::If {
                condition: make(Type::Bool, is_target),
                then_body: body,
                else_body: Vec::new(),
            });
        }
        if !is_store {
            // Every pointer is of one of these kinds.
            let zero = self.zero(ty);
            self.return_parts(zero, &mut output);
        }
        output
    }

    /// The code that compares pointers. Two objects can refer to the same element or field.
    pub(crate) fn compare_pointers(&mut self, ty: GoType) -> Vec<hir::Statement> {
        let pointer_type = self.types.pointer_type(ty);
        let [lhs, rhs] = [0, 1].map(|_| local(self.temporary(pointer_type), pointer_type));
        let truth = |value| {
            hir::Statement::Return(Some(crate::check::constant(neon_nir::Constant::Bool(
                value,
            ))))
        };
        let mut output = vec![hir::Statement::If {
            condition: compare(IntPredicate::Eq, lhs.clone(), rhs.clone()),
            then_body: vec![truth(true)],
            else_body: Vec::new(),
        }];
        for (target, object) in self.types.pointer_targets(ty) {
            let count = match target {
                Target::Variable => continue,
                Target::Element => 2,
                Target::Field(..) => 1,
                Target::Global(_) => 0,
            };
            let object_type = Type::Ref(object);
            let is_target = |pointer: &hir::Expression| {
                let kind = ExpressionKind::InstanceOf(object, Box::new(pointer.clone()));
                make(Type::Bool, kind)
            };
            let both = ExpressionKind::And(Box::new(is_target(&lhs)), Box::new(is_target(&rhs)));
            let mut body = Vec::new();
            let known = [&lhs, &rhs].map(|pointer| {
                let cast = ExpressionKind::Cast(Box::new(pointer.clone()));
                self.keep(make(object_type, cast), &mut body)
            });
            for field in 0..count {
                let ty = self.types.field_type(object, field);
                let [lhs, rhs] = known.clone().map(|object| {
                    let get = ExpressionKind::GetField(Box::new(object), field_index(field));
                    make(ty, get)
                });
                body.push(hir::Statement::If {
                    condition: compare(IntPredicate::Ne, lhs, rhs),
                    then_body: vec![truth(false)],
                    else_body: Vec::new(),
                });
            }
            body.push(truth(true));
            output.push(hir::Statement::If {
                condition: make(Type::Bool, both),
                then_body: body,
                else_body: Vec::new(),
            });
        }
        output.push(truth(false));
        output
    }
}

fn known_object(object: hir::Expression, ty: GoType) -> Place {
    Place::Object(Box::new(ObjectPlace {
        position: Position::LIBRARY,
        base: Base::Known(object),
        ty,
        path: Vec::new(),
    }))
}

/// Creates an operand for a structure that is an object.
pub(crate) fn object_operand(ty: GoType, object: hir::Expression) -> Operand {
    Operand {
        position: Position::LIBRARY,
        ty,
        kind: OperandKind::Object(object),
        is_addressable: true,
    }
}
