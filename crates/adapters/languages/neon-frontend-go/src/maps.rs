//! Maps, and the hash and order of their keys.
//!
//! The library has a generic structure for maps, and functions for what programs do with them; see
//! `library/map.go`. What is created here compares and hashes the keys.

use neon_abi::runtime;
use neon_hir as hir;
use neon_hir::ExpressionKind;
use neon_nir::{BinaryOp as Nir, Constant, ConvertOp, IntPredicate, Type};

use crate::ast::{self, ElementValue};
use crate::check::{Checker, Result, constant};
use crate::error::Position;
use crate::helpers::{Helper, binary};
use crate::lists::{compare, field_index, int, local, make, null, type_of};
use crate::places::Place;
use crate::types::{GoType, Target};
use crate::values::{Operand, OperandKind, cast};

impl Checker<'_> {
    pub(crate) fn map_type(
        &mut self,
        position: Position,
        key: GoType,
        value: GoType,
    ) -> Result<GoType> {
        if self.unknown_types > 0 || !self.is_declared {
            self.unchecked_keys.push((position, key));
        } else {
            self.check_key(position, key)?;
        }
        let ty = self.types.map(key, value);
        let is_open = self.types.is_open(key) || self.types.is_open(value);
        if self.types.map_pointer(ty).is_none() && !is_open {
            let generic = self.library_generic("mapOf")?;
            let map = self.generic_type(position, generic, vec![key, value])?;
            let pointer = self.types.pointer(map);
            self.types.set_map_pointer(ty, pointer);
        }
        Ok(ty)
    }

    /// Checks that keys of a map have `==`.
    pub(crate) fn check_key(&mut self, position: Position, key: GoType) -> Result<()> {
        if self.types.is_comparable(key) {
            return Ok(());
        }
        let key = self.types.name(key);
        position.semantic(format!("invalid map key type {key}"))
    }

    /// Calls a function of the library for a map. The first argument is the map itself.
    fn map_call(
        &mut self,
        position: Position,
        name: &str,
        ty: GoType,
        arguments: Vec<hir::Expression>,
    ) -> Result<Vec<Operand>> {
        let Some((key, value)) = self.types.entry(ty) else {
            return position.semantic("this is not a map");
        };
        let (function, call) = self.call_instance(position, name, &[key, value], arguments)?;
        let types = self.functions[function].results.clone();
        if types.is_empty() {
            return Ok(vec![Operand {
                position,
                ..Operand::value(position, GoType::Nil, call)
            }]);
        }
        Ok(self.results(position, &types, call))
    }

    fn map_procedure(
        &mut self,
        position: Position,
        name: &str,
        ty: GoType,
        arguments: Vec<hir::Expression>,
        output: &mut Vec<hir::Statement>,
    ) -> Result<()> {
        for result in self.map_call(position, name, ty, arguments)? {
            if let OperandKind::Value(call) = result.kind {
                output.push(hir::Statement::Expression(call));
            }
        }
        Ok(())
    }

    /// Checks `map[key]`. Returns the value, and whether there is one.
    pub(crate) fn map_index(
        &mut self,
        position: Position,
        map: Operand,
        key: &ast::Expression,
    ) -> Result<Vec<Operand>> {
        let ty = map.ty;
        let (key_ty, _) = self.types.entry(ty).unwrap_or((GoType::Nil, GoType::Nil));
        let mut arguments = self.parts_of(map);
        let key = self.expression(key)?;
        let key = self.assignable(key, key_ty, "map index")?;
        arguments.extend(self.by_value(key));
        let mut results = self.map_call(position, "mapGet", ty, arguments)?;
        if let Some(found) = results.get_mut(1) {
            found.ty = GoType::UntypedBool;
        }
        Ok(results)
    }

    /// Finds the place of an entry, whose key is evaluated now.
    pub(crate) fn entry_place(
        &mut self,
        position: Position,
        map: Operand,
        key: &ast::Expression,
        output: &mut Vec<hir::Statement>,
    ) -> Result<Place> {
        let ty = map.ty;
        let (key_ty, _) = self.types.entry(ty).unwrap_or((GoType::Nil, GoType::Nil));
        let map = self.parts_of(map);
        let map = self.settle(map, output).swap_remove(0);
        let map = self.keep(map, output);
        let key = self.expression(key)?;
        let key = self.assignable(key, key_ty, "map index")?;
        let key = self.detach(key, output);
        Ok(Place::Entry(position, ty, map, key))
    }

    pub(crate) fn load_entry(
        &mut self,
        position: Position,
        ty: GoType,
        map: &hir::Expression,
        key: &[hir::Expression],
    ) -> Result<Operand> {
        let mut arguments = vec![map.clone()];
        arguments.extend(key.iter().cloned());
        let mut results = self.map_call(position, "mapGet", ty, arguments)?;
        results.truncate(1);
        match results.pop() {
            Some(value) => Ok(value),
            None => position.semantic("invalid library"),
        }
    }

    pub(crate) fn store_entry(
        &mut self,
        position: Position,
        ty: GoType,
        (map, key): (hir::Expression, Vec<hir::Expression>),
        value: Vec<hir::Expression>,
        output: &mut Vec<hir::Statement>,
    ) -> Result<()> {
        let mut arguments = vec![map];
        arguments.extend(key);
        arguments.extend(value);
        self.map_procedure(position, "mapSet", ty, arguments, output)
    }

    /// Checks `map[key]value{ }`.
    pub(crate) fn map_literal(
        &mut self,
        position: Position,
        ty: GoType,
        elements: &[ast::Element],
    ) -> Result<Operand> {
        let (key_ty, value_ty) = self.types.entry(ty).unwrap_or((GoType::Nil, GoType::Nil));
        let mut output = Vec::new();
        let map = self.new_map(position, ty, int(elements.len() as i64))?;
        let map = self.settle(map, &mut output).swap_remove(0);
        let mut seen = std::collections::HashSet::new();
        for element in elements {
            let Some(key) = &element.key else {
                let position = match &element.value {
                    ElementValue::Expression(value) => value.position,
                    ElementValue::Elements(position, _) => *position,
                };
                return position.semantic("missing key in map literal");
            };
            let key = self.literal_value(key, key_ty, "map literal")?;
            if let OperandKind::Constant(constant) = &key.kind
                && self.types.methods(key_ty).is_none()
                && !seen.insert(constant.clone())
            {
                let message = format!("duplicate key {constant} in map literal");
                return key.position.semantic(message);
            }
            let key = self.detach(key, &mut output);
            let value = self.literal_value(&element.value, value_ty, "map literal")?;
            let value = self.detach(value, &mut output);
            let entry = (map.clone(), key);
            self.store_entry(position, ty, entry, value, &mut output)?;
        }
        let parts = Self::bundle(output, vec![map]);
        Ok(self.operand_at(position, ty, parts))
    }

    /// Creates a map with room for a number of entries.
    pub(crate) fn new_map(
        &mut self,
        position: Position,
        ty: GoType,
        size: hir::Expression,
    ) -> Result<Vec<hir::Expression>> {
        let mut results = self.map_call(position, "mapNew", ty, vec![size])?;
        Ok(results
            .pop()
            .map(|map| self.parts_of(map))
            .unwrap_or_default())
    }

    pub(crate) fn map_length(&mut self, position: Position, map: Operand) -> Result<Operand> {
        let ty = map.ty;
        let map = self.parts_of(map);
        let mut results = self.map_call(position, "mapLength", ty, map)?;
        match results.pop() {
            Some(length) => Ok(length),
            None => position.semantic("invalid library"),
        }
    }

    /// Checks `delete(map, key)`.
    pub(crate) fn delete(
        &mut self,
        position: Position,
        arguments: &[ast::Expression],
        output: &mut Vec<hir::Statement>,
    ) -> Result<()> {
        let [map, key] = arguments else {
            return position.semantic("wrong number of arguments in call");
        };
        let map = self.expression(map)?;
        let ty = map.ty;
        let Some((key_ty, _)) = self.types.entry(ty) else {
            let ty = self.types.name(ty);
            return position.semantic(format!("cannot delete from a value of type {ty}"));
        };
        let mut parts = self.parts_of(map);
        let key = self.expression(key)?;
        let key = self.assignable(key, key_ty, "argument to delete")?;
        parts.extend(self.by_value(key));
        self.map_procedure(position, "mapDelete", ty, parts, output)
    }

    /// Checks `clear(value)` for maps and slices.
    pub(crate) fn clear(
        &mut self,
        position: Position,
        arguments: &[ast::Expression],
        output: &mut Vec<hir::Statement>,
    ) -> Result<()> {
        let [value] = arguments else {
            return position.semantic("wrong number of arguments in call");
        };
        let value = self.expression(value)?;
        let ty = value.ty;
        if self.types.entry(ty).is_some() {
            let map = self.parts_of(value);
            return self.map_procedure(position, "mapClear", ty, map, output);
        }
        let element = self.types.element(ty);
        let (GoType::Slice(_), Some(element)) = (self.types.underlying(ty), element) else {
            let ty = self.types.name(ty);
            return position.semantic(format!("cannot clear a value of type {ty}"));
        };
        let parts = self.parts_of(value);
        let (_, call) = self.call_instance(position, "clearSlice", &[element], parts)?;
        output.push(hir::Statement::Expression(call));
        Ok(())
    }

    /// Runs statements for each entry of a map.
    pub(crate) fn range_map(
        &mut self,
        range: &ast::Range,
        map: Operand,
        body: &[ast::Statement],
        label: Option<&str>,
        output: &mut Vec<hir::Statement>,
    ) -> Result<()> {
        let position = map.position;
        let ty = map.ty;
        let parts = self.parts_of(map);
        let mut results = self.map_call(position, "mapIterate", ty, parts)?;
        let iterator = results.pop().map(|iterator| self.parts_of(iterator));
        let iterator = self.settle(iterator.unwrap_or_default(), output);
        let id = self.new_loop();
        self.push_loop(id, label);
        self.frame.scopes.push(std::collections::HashMap::new());
        let mut statements = Vec::new();
        let results = self.map_call(position, "mapNext", ty, iterator)?;
        let mut values = Vec::new();
        for result in results {
            let ty = result.ty;
            let parts = self.detach(result, &mut statements);
            values.push(self.operand(ty, parts));
        }
        let found = crate::values::value_of(values.remove(0));
        statements.push(hir::Statement::If {
            condition: found,
            then_body: Vec::new(),
            else_body: vec![hir::Statement::Break(id)],
        });
        self.bind_range(range, values, "range clause", &mut statements)?;
        statements.push(hir::Statement::Block(self.block(body)?));
        self.frame.scopes.pop();
        self.frame.targets.pop();
        output.push(hir::Statement::Loop(hir::Loop {
            id,
            condition: None,
            is_condition_last: false,
            body: statements,
            update: Vec::new(),
        }));
        Ok(())
    }

    // Keys

    /// The code that computes the hash of a value of a type. If there is none, the program panics,
    /// with other words for maps without entries.
    pub(crate) fn hash_code(
        &mut self,
        ty: GoType,
        is_empty: bool,
    ) -> Result<(usize, Vec<hir::Statement>)> {
        let first = self.locals("key", ty);
        let count = self.frame.locals.len();
        let parts = self.local_parts(first, ty);
        let mut output = Vec::new();
        let hash = self.hash_parts(ty, parts, is_empty, &mut output)?;
        output.push(hir::Statement::Return(Some(hash)));
        Ok((count, output))
    }

    fn mix(&mut self, lhs: hir::Expression, rhs: hir::Expression) -> Result<hir::Expression> {
        let function = self.library_function("mixHash")?;
        Ok(self.invoke(Position::LIBRARY, function, vec![lhs, rhs]))
    }

    fn hash_parts(
        &mut self,
        ty: GoType,
        mut parts: Vec<hir::Expression>,
        is_empty: bool,
        output: &mut Vec<hir::Statement>,
    ) -> Result<hir::Expression> {
        let call =
            |function, arguments| make(Type::I64, ExpressionKind::RuntimeCall(function, arguments));
        Ok(match self.types.underlying(ty) {
            GoType::String => call(&runtime::GO_HASH_BYTES, parts),
            GoType::Bool => {
                let kind = ExpressionKind::Convert(ConvertOp::ZExt, Box::new(parts.remove(0)));
                self.mix(int(1), make(Type::I64, kind))?
            }
            GoType::Interface(_) => {
                let hash = self.helper(Helper::HashAny(is_empty));
                make(Type::I64, ExpressionKind::Call(hash, parts))
            }
            GoType::Pointer(_) | GoType::Channel(_) => {
                let target = self.types.target(ty).unwrap_or(ty);
                if target == ty || self.types.is_compound(target) {
                    let address = self.address_number(parts.remove(0));
                    self.mix(int(2), address)?
                } else {
                    let hash = self.helper(Helper::HashPointer(self.types.underlying(target)));
                    make(Type::I64, ExpressionKind::Call(hash, parts))
                }
            }
            GoType::Structure(_) => {
                let fields = self.types.fields(ty).unwrap_or_default().to_vec();
                if fields.is_empty() {
                    return Ok(int(3));
                }
                let mut hash = int(3);
                let mut rest = parts.into_iter();
                for field in fields {
                    let count = self.types.parts_count(field.ty);
                    let parts: Vec<_> = rest.by_ref().take(count).collect();
                    if field.name == "_" {
                        continue;
                    }
                    let own = self.hash_parts(field.ty, parts, is_empty, output)?;
                    hash = self.mix(hash, own)?;
                    hash = self.keep(hash, output);
                }
                hash
            }
            GoType::Array(_) => {
                let element = self.types.element(ty).unwrap_or(GoType::Uint8);
                let length = self.types.length(ty).unwrap_or(0);
                let hash = self.temporary(Type::I64);
                output.push(hir::Statement::Declare(hash, Some(int(4))));
                let array = parts.remove(0);
                self.try_count_up(
                    int(length),
                    |checker, index, output| {
                        let parts = checker.element(array, index, element, output);
                        let parts = checker.settle(parts, output);
                        let own = checker.hash_parts(element, parts, is_empty, output)?;
                        let mixed = checker.mix(local(hash, Type::I64), own)?;
                        output.push(crate::helpers::assign(hash, mixed));
                        Ok(())
                    },
                    output,
                )?;
                local(hash, Type::I64)
            }
            basic if basic.is_float() => {
                let value = cast(parts.remove(0), basic, GoType::Float64);
                call(&runtime::GO_HASH_FLOAT, vec![value])
            }
            basic => {
                let value = cast(parts.remove(0), basic, GoType::Int64);
                self.mix(int(1), value)?
            }
        })
    }

    /// The code that computes the hash of what an interface holds.
    pub(crate) fn hash_any(&mut self, is_empty: bool) -> Result<Vec<hir::Statement>> {
        let any = Type::Ref(self.types.any_object());
        let object = local(self.temporary(any), any);
        let mut output = vec![hir::Statement::If {
            condition: compare(IntPredicate::Eq, object.clone(), null(any)),
            then_body: vec![hir::Statement::Return(Some(int(5)))],
            else_body: Vec::new(),
        }];
        let mut result = Ok(());
        self.for_each_type(&object, &mut output, |checker, ty, _, body| {
            let mut code = |checker: &mut Self| -> Result<()> {
                if !checker.types.is_comparable(ty) {
                    let name = checker.types.full_name(ty);
                    let mut arguments = checker.text(&name);
                    arguments.push(constant(Constant::Bool(is_empty)));
                    let call =
                        checker.call_library(Position::LIBRARY, "panicUnhashable", arguments)?;
                    body.push(call);
                    body.push(hir::Statement::Unreachable);
                    return Ok(());
                }
                let value = checker.held_value(&object, ty, body);
                let parts = checker.parts_of(value);
                let hash = checker.helper(Helper::Hash(ty, is_empty));
                let hash = make(Type::I64, ExpressionKind::Call(hash, parts));
                body.push(hir::Statement::Return(Some(hash)));
                Ok(())
            };
            result = std::mem::replace(&mut result, Ok(())).and(code(checker));
            true
        });
        output.push(hir::Statement::Unreachable);
        result.map(|()| output)
    }

    /// The code that computes the hash of a pointer. Equal ones can be different objects.
    pub(crate) fn hash_pointer(&mut self, ty: GoType) -> Result<Vec<hir::Statement>> {
        let pointer_type = self.types.pointer_type(ty);
        let pointer = local(self.temporary(pointer_type), pointer_type);
        let mut output = Vec::new();
        for (target, object) in self.types.pointer_targets(ty) {
            let count = match target {
                Target::Variable => continue,
                Target::Element => 2,
                Target::Field(..) => 1,
                Target::Global(_) => 0,
            };
            let object_type = Type::Ref(object);
            let mut body = Vec::new();
            let known = make(object_type, ExpressionKind::Cast(Box::new(pointer.clone())));
            let known = self.keep(known, &mut body);
            let number = match target {
                Target::Field(structure, field) => structure * 1000 + field,
                Target::Global(global) => global,
                _ => 0,
            };
            let mut hash = int(6 + number as i64);
            for field in 0..count {
                let ty = self.types.field_type(object, field);
                let get = ExpressionKind::GetField(Box::new(known.clone()), field_index(field));
                let value = make(ty, get);
                let value = match ty {
                    Type::Ref(_) => self.address_number(value),
                    _ => value,
                };
                hash = self.mix(hash, value)?;
            }
            body.push(hir::Statement::Return(Some(hash)));
            let is_target = ExpressionKind::InstanceOf(object, Box::new(pointer.clone()));
            output.push(hir::Statement::If {
                condition: make(Type::Bool, is_target),
                then_body: body,
                else_body: Vec::new(),
            });
        }
        let address = self.address_number(pointer);
        let hash = self.mix(int(2), address)?;
        output.push(hir::Statement::Return(Some(hash)));
        Ok(output)
    }

    /// The code that decides which of two keys `fmt` writes first.
    pub(crate) fn order_code(&mut self, ty: GoType) -> Result<(usize, Vec<hir::Statement>)> {
        let [lhs, rhs] = [0, 1].map(|_| self.locals("key", ty));
        let count = self.frame.locals.len();
        let [lhs, rhs] = [lhs, rhs].map(|first| self.local_parts(first, ty));
        let mut output = Vec::new();
        let order = self.order_parts(ty, lhs, rhs, &mut output)?;
        output.push(hir::Statement::Return(Some(order)));
        Ok((count, output))
    }

    fn order_parts(
        &mut self,
        ty: GoType,
        mut lhs: Vec<hir::Expression>,
        mut rhs: Vec<hir::Expression>,
        output: &mut Vec<hir::Statement>,
    ) -> Result<hir::Expression> {
        let decide = |order: hir::Expression| hir::Statement::If {
            condition: compare(IntPredicate::Ne, order.clone(), int(0)),
            then_body: vec![hir::Statement::Return(Some(order))],
            else_body: Vec::new(),
        };
        let numbers = |lhs: hir::Expression, rhs: hir::Expression, is_unsigned: bool| {
            let predicate = if is_unsigned {
                IntPredicate::Ult
            } else {
                IntPredicate::Slt
            };
            let choose = |condition, value, otherwise| {
                let kind = ExpressionKind::Conditional(
                    Box::new(condition),
                    Box::new(value),
                    Box::new(otherwise),
                );
                make(Type::I64, kind)
            };
            let is_less = compare(predicate, lhs.clone(), rhs.clone());
            let is_greater = compare(predicate, rhs, lhs);
            choose(is_less, int(-1), choose(is_greater, int(1), int(0)))
        };
        Ok(match self.types.underlying(ty) {
            GoType::String => {
                let arguments = lhs.into_iter().chain(rhs).collect();
                let order = ExpressionKind::RuntimeCall(&runtime::COMPARE_BYTES, arguments);
                let order = make(Type::I32, order);
                make(
                    Type::I64,
                    ExpressionKind::Convert(ConvertOp::SExt, Box::new(order)),
                )
            }
            GoType::Bool => {
                let [lhs, rhs] = [lhs.remove(0), rhs.remove(0)].map(|value| {
                    make(
                        Type::I64,
                        ExpressionKind::Convert(ConvertOp::ZExt, Box::new(value)),
                    )
                });
                binary(Nir::Sub, lhs, rhs)
            }
            GoType::Interface(_) => {
                let order = self.helper(Helper::OrderAny);
                lhs.append(&mut rhs);
                make(Type::I64, ExpressionKind::Call(order, lhs))
            }
            GoType::Pointer(_) | GoType::Channel(_) => {
                let lhs = self.address_number(lhs.remove(0));
                let rhs = self.address_number(rhs.remove(0));
                numbers(lhs, rhs, false)
            }
            GoType::Structure(_) => {
                let fields = self.types.fields(ty).unwrap_or_default().to_vec();
                let (mut lhs, mut rhs) = (lhs.into_iter(), rhs.into_iter());
                for field in fields {
                    let count = self.types.parts_count(field.ty);
                    let lhs = lhs.by_ref().take(count).collect();
                    let rhs = rhs.by_ref().take(count).collect();
                    let order = self.order_parts(field.ty, lhs, rhs, output)?;
                    let order = self.keep(order, output);
                    output.push(decide(order));
                }
                int(0)
            }
            GoType::Array(_) => {
                let element = self.types.element(ty).unwrap_or(GoType::Uint8);
                let length = self.types.length(ty).unwrap_or(0);
                let (lhs, rhs) = (lhs.remove(0), rhs.remove(0));
                self.try_count_up(
                    int(length),
                    |checker, index, output| {
                        let lhs = checker.element(lhs, index.clone(), element, output);
                        let lhs = checker.settle(lhs, output);
                        let rhs = checker.element(rhs, index, element, output);
                        let rhs = checker.settle(rhs, output);
                        let order = checker.order_parts(element, lhs, rhs, output)?;
                        let order = checker.keep(order, output);
                        output.push(decide(order));
                        Ok(())
                    },
                    output,
                )?;
                int(0)
            }
            basic if basic.is_float() => {
                let values = [lhs.remove(0), rhs.remove(0)];
                let values = values.map(|value| cast(value, basic, GoType::Float64));
                let function = self.library_function("orderFloats")?;
                self.invoke(Position::LIBRARY, function, values.to_vec())
            }
            basic => numbers(lhs.remove(0), rhs.remove(0), basic.is_unsigned()),
        })
    }

    /// The code that orders what interfaces hold. Go does not say which type comes first.
    pub(crate) fn order_any(&mut self) -> Vec<hir::Statement> {
        let any = Type::Ref(self.types.any_object());
        let [lhs, rhs] = [0, 1].map(|_| local(self.temporary(any), any));
        let mut output = Vec::new();
        for (value, order) in [(&lhs, -1), (&rhs, 1)] {
            output.push(hir::Statement::If {
                condition: compare(IntPredicate::Eq, value.clone(), null(any)),
                then_body: vec![hir::Statement::Return(Some(int(order)))],
                else_body: Vec::new(),
            });
        }
        let kinds = [&lhs, &rhs].map(|value| {
            let kind = ExpressionKind::Convert(ConvertOp::SExt, Box::new(type_of(value.clone())));
            make(Type::I64, kind)
        });
        let [lhs_kind, rhs_kind] = kinds.map(|kind| self.keep(kind, &mut output));
        output.push(hir::Statement::If {
            condition: compare(IntPredicate::Ne, lhs_kind.clone(), rhs_kind.clone()),
            then_body: vec![hir::Statement::Return(Some(binary(
                Nir::Sub,
                lhs_kind,
                rhs_kind,
            )))],
            else_body: Vec::new(),
        });
        self.for_each_type(&lhs.clone(), &mut output, |checker, ty, _, body| {
            if !checker.types.is_comparable(ty) {
                return false;
            }
            let mut arguments = Vec::new();
            for value in [&lhs, &rhs] {
                let value = checker.held_value(value, ty, body);
                arguments.extend(checker.parts_of(value));
            }
            let order = checker.helper(Helper::Order(ty));
            let order = make(Type::I64, ExpressionKind::Call(order, arguments));
            body.push(hir::Statement::Return(Some(order)));
            true
        });
        output.push(hir::Statement::Return(Some(int(0))));
        output
    }
}
