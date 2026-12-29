//! Methods, function literals and functions as values.
//!
//! NIR has no addresses of functions. A function as a value is an object whose type says which
//! one it is. A call of a value compares that type with those of all functions of the program
//! that are used as values with the same signature.

use std::collections::HashMap;

use neon_hir as hir;
use neon_hir::{ExpressionKind, FunctionIndex, LocalId};
use neon_nir::{HeapType, IntPredicate, Type};

use crate::ast;
use crate::check::{Checker, Entity, Frame, Reference, Result, location};
use crate::error::Position;
use crate::helpers::Helper;
use crate::lists::{compare, field_index, local, make, type_index, type_of};
use crate::places::Located;
use crate::selection::{Found, Selection};
use crate::types::{GoType, Signature};
use crate::values::Operand;

/// A function that is used as a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Callable {
    /// A function or method of the package. A method takes its receiver as the first argument.
    Known(usize),
    /// A function literal. It takes its own object as the first argument.
    Literal(usize),
    /// A method whose receiver is in the object.
    Bound(usize),
    /// A deferred call whose arguments are in the object, by its position in
    /// [`Checker::deferred`].
    Deferred(usize),
}

/// A variable of the surrounding function that a function literal uses.
pub(crate) struct Capture {
    outer: LocalId,
    inner: LocalId,
    types: Vec<Type>,
}

/// A call whose function and arguments are known.
pub(crate) struct Prepared {
    pub(crate) function: usize,
    pub(crate) results: Vec<GoType>,
    pub(crate) parts: Vec<hir::Expression>,
}

/// What a call runs.
enum Callee {
    Known(usize),
    /// The supertype of all functions with this signature.
    Value(GoType),
}

impl Checker<'_> {
    // Variables of surrounding functions

    fn frame_at(&mut self, level: usize) -> &mut Frame {
        if level < self.outer.len() {
            &mut self.outer[level]
        } else {
            &mut self.frame
        }
    }

    /// Finds what a name means in a function and those around it. A variable of another one is
    /// passed on.
    pub(crate) fn find_local(&mut self, level: usize, name: &str) -> Option<Entity> {
        let frame = self.frame_at(level);
        let mut scopes = frame.scopes.iter().rev();
        let known = scopes.find_map(|scope| scope.get(name));
        if let Some(entity) = known.or_else(|| frame.captured.get(name)) {
            return Some(entity.clone());
        }
        if !frame.is_literal {
            return frame.types.get(name).map(|&ty| Entity::Type(ty));
        }
        let entity = self.find_local(level - 1, name)?;
        let (outer, ty, is_boxed) = match entity {
            Entity::Variable(local, ty) => (local, ty, false),
            Entity::Boxed(local, ty) => (local, ty, true),
            other => return Some(other),
        };
        let types = if is_boxed {
            vec![self.box_type(ty)]
        } else {
            self.types.parts(ty)
        };
        if !is_boxed && self.types.length(ty).is_none() {
            self.needs_object_at(level - 1, outer);
        }
        let frame = self.frame_at(level);
        let inner = LocalId(frame.locals.len());
        for &ty in &types {
            let name = name.to_owned();
            frame.locals.push(hir::Local { name, ty });
        }
        frame.captures.push(Capture {
            outer,
            inner,
            types,
        });
        let entity = if is_boxed {
            Entity::Boxed(inner, ty)
        } else {
            Entity::Variable(inner, ty)
        };
        frame.captured.insert(name.to_owned(), entity.clone());
        Some(entity)
    }

    /// Remembers that a variable needs an object, since something refers to it.
    pub(crate) fn needs_object(&mut self, id: LocalId) {
        self.needs_object_at(self.outer.len(), id);
    }

    fn needs_object_at(&mut self, level: usize, id: LocalId) {
        let frame = self.frame_at(level);
        // Those of other functions were remembered when they were found.
        let is_captured = frame.captures.iter().any(|capture| {
            (capture.inner.0..capture.inner.0 + capture.types.len()).contains(&id.0)
        });
        // This can be a field, whose variables follow the first one of the structure.
        let declared = frame.declared.range(..=id).next_back();
        if let Some((_, &position)) = declared.filter(|_| !is_captured) {
            self.boxed.insert(position);
        }
    }

    /// Remembers that the value of a variable is used.
    pub(crate) fn mark_used(&mut self, id: LocalId) {
        let mut id = id;
        for level in (0..=self.outer.len()).rev() {
            let frame = self.frame_at(level);
            frame.unused.remove(&id);
            match frame.captures.iter().find(|capture| capture.inner == id) {
                Some(capture) => id = capture.outer,
                None => return,
            }
        }
    }

    // Calls

    /// Returns the type that an expression stands for, if it does.
    pub(crate) fn as_type(&mut self, source: &ast::Expression) -> Result<Option<GoType>> {
        Ok(match &source.kind {
            ast::ExpressionKind::Group(inner) => self.as_type(inner)?,
            ast::ExpressionKind::Type(ty) => Some(self.ty(ty)?),
            ast::ExpressionKind::Index(base, _) | ast::ExpressionKind::Instance(base, _) => {
                let ast::ExpressionKind::Name(name) = &base.kind else {
                    return Ok(None);
                };
                if !matches!(self.lookup(name), Some(Entity::GenericType(_))) {
                    return Ok(None);
                }
                match crate::parser::as_type(source) {
                    Some(ty) => Some(self.ty(&ty)?),
                    None => return source.position.semantic("a type argument must be a type"),
                }
            }
            ast::ExpressionKind::Name(name) => match self.lookup(name) {
                Some(Entity::GenericType(_)) => {
                    let message = format!("cannot use generic type {name} without instantiation");
                    return source.position.semantic(message);
                }
                Some(Entity::Type(ty)) => Some(ty),
                Some(Entity::PackageType(index)) => {
                    Some(self.package_type(index, source.position)?)
                }
                _ => None,
            },
            ast::ExpressionKind::Select(package, name) => match &package.kind {
                ast::ExpressionKind::Name(package) => self.type_of_package(package, name)?,
                _ => None,
            },
            ast::ExpressionKind::Dereference(inner) => {
                let target = self.as_type(inner)?;
                target.map(|target| self.types.pointer(target))
            }
            _ => None,
        })
    }

    /// Finds out what a call runs, along with the arguments that are not in the parentheses.
    /// `None` for conversions and what is part of the language.
    fn callee(
        &mut self,
        source: &ast::Expression,
    ) -> Result<Option<(Callee, Signature, Vec<hir::Expression>)>> {
        let position = source.position;
        match &source.kind {
            ast::ExpressionKind::Group(inner) => return self.callee(inner),
            ast::ExpressionKind::Name(name) => match self.lookup(name) {
                Some(Entity::Function(index)) => {
                    self.refer_to(position, index);
                    let signature = self.functions[index].clone();
                    return Ok(Some((Callee::Known(index), signature, Vec::new())));
                }
                Some(Entity::Builtin(_)) => return Ok(None),
                None => return self.unknown(name, position),
                _ => {}
            },
            ast::ExpressionKind::Select(base, name)
                if self.as_type(base)?.is_none() && self.as_type(source)?.is_none() =>
            {
                if let Some(name) = self.package_member(source)? {
                    let function = self.package_function(position, &name)?;
                    let signature = self.functions[function].clone();
                    return Ok(Some((Callee::Known(function), signature, Vec::new())));
                }
                let mut output = Vec::new();
                let base = self.located(base, &mut output)?;
                let ty = self.located_type(&base);
                let selection = self.selection(position, ty, name)?;
                if selection.found != Found::Field {
                    let (method, receiver) =
                        self.method_call(position, base, &selection, &mut output)?;
                    let receiver = Self::bundle(output, receiver);
                    self.refer_to(position, method);
                    let signature = self.functions[method].clone();
                    return Ok(Some((Callee::Known(method), signature, receiver)));
                }
                let field = self.follow(position, base, &selection.path, &mut output)?;
                let field = self.located_value(field, &mut output);
                return self.called_value(position, field, output).map(Some);
            }
            _ => {}
        }
        if self.as_type(source)?.is_some() {
            return Ok(None);
        }
        let value = self.expression(source)?;
        self.called_value(position, value, Vec::new()).map(Some)
    }

    fn called_value(
        &mut self,
        position: Position,
        value: Operand,
        output: Vec<hir::Statement>,
    ) -> Result<(Callee, Signature, Vec<hir::Expression>)> {
        let ty = self.types.underlying(value.ty);
        let Some(signature) = self.types.signature(ty).cloned() else {
            let ty = self.types.name(value.ty);
            return position.semantic(format!("cannot call a value of type {ty}"));
        };
        let parts = self.parts_of(value);
        Ok((Callee::Value(ty), signature, Self::bundle(output, parts)))
    }

    /// Remembers that something refers to a function, whose code can use variables that have to
    /// be initialized first.
    fn refer_to(&mut self, position: Position, function: usize) {
        if !position.is_library {
            self.references.insert(Reference::Function(function));
        }
    }

    /// Returns the parts of a receiver, given what is in front of the name of the method.
    pub(crate) fn receiver(
        &mut self,
        position: Position,
        base: Located,
        selection: &Selection,
        method: usize,
        output: &mut Vec<hir::Statement>,
    ) -> Result<Vec<hir::Expression>> {
        let holder = self.follow(position, base, &selection.path, output)?;
        let is_pointer = self.types.target(self.located_type(&holder)).is_some();
        if self.needs_pointer(method) {
            if is_pointer {
                let pointer = self.located_value(holder, output);
                return Ok(self.parts_of(pointer));
            }
            return match holder {
                Located::Place(place) => Ok(vec![self.address(&place, output)]),
                Located::Value(value) => {
                    let ty = self.types.name(value.ty);
                    position.semantic(format!(
                        "cannot call a pointer method on a value of type {ty}"
                    ))
                }
            };
        }
        let mut value = self.located_value(holder, output);
        if is_pointer {
            let place = self.pointee(position, value, output)?;
            value = self.load(&place, output);
        }
        Ok(self.by_value(value))
    }

    /// Calls a method that returns text, and returns the parts of that.
    pub(crate) fn text_of(
        &mut self,
        base: Located,
        selection: &Selection,
        output: &mut Vec<hir::Statement>,
    ) -> Result<Vec<hir::Expression>> {
        let position = Position::LIBRARY;
        let (method, receiver) = self.method_call(position, base, selection, output)?;
        let call = self.invoke(position, method, receiver);
        let mut results = self.results(position, &[GoType::String], call);
        let text = results
            .pop()
            .map(|text| self.parts_of(text))
            .unwrap_or_default();
        Ok(self.settle(text, output))
    }

    /// Checks a call of a function. Returns the types of its results along with the code, or
    /// `None` for conversions and what is part of the language.
    pub(crate) fn function_call(
        &mut self,
        position: Position,
        callee: &ast::Expression,
        arguments: &[ast::Expression],
        is_spread: bool,
    ) -> Result<Option<(Vec<GoType>, hir::Expression)>> {
        let prepared = self.prepare_call(position, callee, arguments, is_spread)?;
        Ok(prepared.map(|prepared| {
            let result = prepared.results.first();
            let call = hir::Expression {
                ty: result.map(|&result| self.types.parts(result)[0]),
                kind: ExpressionKind::Call(FunctionIndex(prepared.function), prepared.parts),
                location: Some(location(position)),
            };
            (prepared.results, call)
        }))
    }

    /// Checks a function and its arguments, like [`function_call`](Self::function_call).
    pub(crate) fn prepare_call(
        &mut self,
        position: Position,
        callee: &ast::Expression,
        arguments: &[ast::Expression],
        is_spread: bool,
    ) -> Result<Option<Prepared>> {
        if let Some((generic, explicit)) = self.generic_function(callee)? {
            let arguments = if arguments.is_empty() {
                Vec::new()
            } else {
                self.operands(arguments)?
            };
            let types = self.infer(position, generic, &explicit, &arguments, is_spread)?;
            let function = self.function_instance(callee.position, generic, types)?;
            self.refer_to(position, function);
            let signature = self.functions[function].clone();
            let parts = self.arguments_of(position, &signature, arguments, is_spread)?;
            return Ok(Some(Prepared {
                function,
                results: signature.results,
                parts,
            }));
        }
        let Some((callee, signature, mut parts)) = self.callee(callee)? else {
            return Ok(None);
        };
        parts.extend(self.arguments(position, &signature, arguments, is_spread)?);
        let index = match callee {
            Callee::Known(index) => index,
            Callee::Value(ty) => self.helper(Helper::Call(ty)).0,
        };
        Ok(Some(Prepared {
            function: index,
            results: signature.results,
            parts,
        }))
    }

    // Functions as values

    /// Creates the object for a function with values in it, which must have no effects.
    pub(crate) fn callable(
        &mut self,
        ty: GoType,
        callable: Callable,
        values: Vec<hir::Expression>,
        output: &mut Vec<hir::Statement>,
    ) -> hir::Expression {
        let types: Vec<Type> = values
            .iter()
            .map(|value| value.ty.unwrap_or(Type::I64))
            .collect();
        let object = self.callable_type(ty, callable, &types);
        let new = make(Type::Ref(object), ExpressionKind::NewObject(object));
        let object = self.keep(new, output);
        Self::write_fields(&object, 0, values, output);
        let supertype = self.types.parts(ty)[0];
        make(supertype, ExpressionKind::Cast(Box::new(object)))
    }

    fn callable_type(
        &mut self,
        ty: GoType,
        callable: Callable,
        fields: &[Type],
    ) -> neon_nir::HeapTypeId {
        let GoType::Function(signature) = ty else {
            return self.types.any_array();
        };
        let supertype = self.types.function_object(signature);
        let known = self.callables.entry(signature).or_default().get(&callable);
        if let Some(&known) = known {
            return known;
        }
        let name = format!(
            "func {signature} {callable:?} {}",
            self.types.heap_types.len()
        );
        let object = self.types.heap_type(HeapType::opaque(&name));
        self.types
            .set_fields(object, &name, fields, Some(supertype));
        let callables = self.callables.entry(signature).or_default();
        callables.insert(callable, object);
        object
    }

    /// Returns a function of the package as a value.
    pub(crate) fn function_value(&mut self, position: Position, index: usize) -> Operand {
        self.refer_to(position, index);
        let mut signature = self.functions[index].clone();
        if let Some(&receiver) = self.receivers.get(&index) {
            signature.parameters.insert(0, receiver);
        }
        let ty = self.types.function(signature);
        let mut output = Vec::new();
        let value = self.callable(ty, Callable::Known(index), Vec::new(), &mut output);
        let parts = Self::bundle(output, vec![value]);
        self.operand_at(position, ty, parts)
    }

    /// Checks `base.name` where that is a method or part of a type.
    pub(crate) fn select_expression(
        &mut self,
        position: Position,
        base: &ast::Expression,
        name: &str,
    ) -> Result<Operand> {
        if let Some(ty) = self.as_type(base)? {
            return self.method_of_type(position, ty, name);
        }
        let mut output = Vec::new();
        let base = self.located(base, &mut output)?;
        let ty = self.located_type(&base);
        let selection = self.selection(position, ty, name)?;
        if selection.found == Found::Field {
            let field = self.follow(position, base, &selection.path, &mut output)?;
            let mut value = self.located_value(field, &mut output);
            value.position = position;
            return Ok(self.with_effects(output, value));
        }
        // The receiver is evaluated now, not when the function is called.
        let (method, receiver) = self.method_call(position, base, &selection, &mut output)?;
        let receiver: Vec<_> = receiver
            .into_iter()
            .map(|part| self.keep(part, &mut output))
            .collect();
        if let (Found::Dynamic(_), Some(value)) = (selection.found, receiver.first()) {
            self.check_pointer(position, value, &mut output);
        }
        self.refer_to(position, method);
        let ty = self.types.function(self.functions[method].clone());
        let value = self.callable(ty, Callable::Bound(method), receiver, &mut output);
        let parts = Self::bundle(output, vec![value]);
        Ok(self.operand_at(position, ty, parts))
    }

    fn method_of_type(&mut self, position: Position, ty: GoType, name: &str) -> Result<Operand> {
        let selection = self.selection(position, ty, name)?;
        let shown = self.types.name(ty);
        let method = match selection.found {
            Found::Method(method) => method,
            Found::Dynamic(_) => return position.unsupported("methods of interfaces as functions"),
            Found::Field => {
                return position.semantic(format!("{shown}.{name} undefined (it is not a method)"));
            }
        };
        let is_pointer = self.types.target(ty).is_some();
        if selection.path.is_empty() && self.needs_pointer(method) == is_pointer {
            return Ok(self.function_value(position, method));
        }
        if selection.path.is_empty() && !is_pointer {
            let message =
                format!("invalid method expression {shown}.{name} (needs pointer receiver)");
            return position.semantic(message);
        }
        position.unsupported("methods of embedded fields or behind pointers as functions of types")
    }

    /// Checks a function literal and creates its object.
    pub(crate) fn literal(&mut self, function: &ast::Function) -> Result<Operand> {
        let position = function.name.position;
        let signature = self.signature(&function.signature)?;
        let ty = self.types.function(signature.clone());
        // The function around it can be checked more than once.
        let key = (self.frame.function, position);
        let index = match self.literals.get(&key) {
            Some(&index) => {
                self.functions[index] = signature;
                index
            }
            None => {
                let index = self.new_function(signature);
                self.literals.insert(key, index);
                index
            }
        };
        self.new_literals.insert(index);
        let object = self.types.heap_type(HeapType::opaque("func"));
        let object_type = Type::Ref(object);
        let frame = Frame {
            is_literal: true,
            function: index,
            is_library: self.frame.is_library,
            ..Frame::default()
        };
        self.outer.push(std::mem::replace(&mut self.frame, frame));
        let own = self.temporary(object_type);
        let name = format!("main.func.{}.{}.{index}", position.line, position.column);
        self.function_code(index, function, name)?;
        let captures = std::mem::take(&mut self.frame.captures);
        self.frame = self.outer.pop().unwrap_or_default();

        let mut types = Vec::new();
        let mut values = Vec::new();
        let mut start = Vec::new();
        for capture in captures {
            for (part, ty) in capture.types.into_iter().enumerate() {
                let get = ExpressionKind::GetField(
                    Box::new(local(own, object_type)),
                    field_index(types.len()),
                );
                let inner = LocalId(capture.inner.0 + part);
                start.push(hir::Statement::Declare(inner, Some(make(ty, get))));
                values.push(local(LocalId(capture.outer.0 + part), ty));
                types.push(ty);
            }
        }
        if let Some(code) = &mut self.code[index] {
            start.append(&mut code.body);
            code.body = start;
        }
        let GoType::Function(signature) = ty else {
            return position.semantic("invalid function");
        };
        let supertype = self.types.function_object(signature);
        let name = format!("func {signature} literal {}", object.as_u32());
        self.types
            .set_fields(object, &name, &types, Some(supertype));
        let callables = self.callables.entry(signature).or_default();
        callables.insert(Callable::Literal(index), object);
        let mut output = Vec::new();
        let new = make(object_type, ExpressionKind::NewObject(object));
        let object = self.keep(new, &mut output);
        Self::write_fields(&object, 0, values, &mut output);
        let supertype = Type::Ref(supertype);
        let value = make(supertype, ExpressionKind::Cast(Box::new(object)));
        let parts = Self::bundle(output, vec![value]);
        Ok(self.operand_at(position, ty, parts))
    }

    /// Forgets the function literals of a function, which is checked again.
    pub(crate) fn forget_literals(&mut self) {
        for callables in self.callables.values_mut() {
            callables.retain(|callable, _| match callable {
                Callable::Literal(index) => !self.new_literals.contains(index),
                _ => true,
            });
        }
        self.new_literals.clear();
    }

    /// The code that calls a function value. It is created after everything else, when all
    /// functions that can be meant are known.
    pub(crate) fn dispatch(&mut self, ty: GoType) -> (usize, Option<Type>, Vec<hir::Statement>) {
        let signature = self.types.signature(ty).cloned().unwrap_or_default();
        let object_type = self.types.parts(ty)[0];
        let function = local(self.temporary(object_type), object_type);
        let mut arguments = Vec::new();
        for &parameter in &signature.parameters {
            for ty in self.types.parts(parameter) {
                arguments.push(local(self.temporary(ty), ty));
            }
        }
        let count = self.frame.locals.len();
        let result = signature
            .results
            .first()
            .map(|&result| self.types.parts(result)[0]);
        let mut output = Vec::new();
        self.check_pointer(Position::LIBRARY, &function, &mut output);
        let callables = match ty {
            GoType::Function(index) => self.callables.get(&index).cloned().unwrap_or_default(),
            _ => std::collections::BTreeMap::new(),
        };
        let kind = self.temporary(Type::I32);
        output.push(hir::Statement::Declare(
            kind,
            Some(type_of(function.clone())),
        ));
        for (callable, object) in callables {
            let mut body = Vec::new();
            let known = make(
                Type::Ref(object),
                ExpressionKind::Cast(Box::new(function.clone())),
            );
            let known = self.keep(known, &mut body);
            let mut result = result;
            let mut arguments = &arguments[..];
            let (index, mut parts) = match callable {
                Callable::Deferred(position) => {
                    let (index, own_result) = self.deferred[position];
                    result = own_result;
                    arguments = &[];
                    let fields = 0..self.types.field_count(object);
                    let fields = fields.map(|field| {
                        let ty = self.types.field_type(object, field);
                        let object = Box::new(known.clone());
                        make(ty, ExpressionKind::GetField(object, field_index(field)))
                    });
                    (index, fields.collect())
                }
                Callable::Known(index) => (index, Vec::new()),
                Callable::Literal(index) => (index, vec![known]),
                Callable::Bound(index) => {
                    let receiver = self.receivers.get(&index).copied().unwrap_or(GoType::Nil);
                    let types = self.types.parts(receiver).into_iter().enumerate();
                    let fields = types.map(|(field, ty)| {
                        let object = Box::new(known.clone());
                        make(ty, ExpressionKind::GetField(object, field_index(field)))
                    });
                    (index, fields.collect())
                }
            };
            parts.extend(arguments.iter().cloned());
            let call = hir::Expression {
                ty: result,
                kind: ExpressionKind::Call(FunctionIndex(index), parts),
                location: None,
            };
            if !self.recovering.contains(&index) {
                body.extend(self.hide_panic());
            }
            if result.is_some() && !matches!(callable, Callable::Deferred(_)) {
                body.push(hir::Statement::Return(Some(call)));
            } else {
                body.push(hir::Statement::Expression(call));
                body.push(hir::Statement::Return(None));
            }
            output.push(hir::Statement::If {
                condition: compare(IntPredicate::Eq, local(kind, Type::I32), type_index(object)),
                then_body: body,
                else_body: Vec::new(),
            });
        }
        output.push(hir::Statement::Unreachable);
        (count, result, output)
    }
}

/// The names that a function literal took from the functions around it.
pub(crate) type Captured = HashMap<String, Entity>;
