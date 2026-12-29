//! Checks statements and turns them into HIR.

use std::collections::{HashMap, HashSet};

use neon_abi::runtime::{self, RuntimeFunction};
use neon_hir as hir;
use neon_hir::{ExpressionKind, LoopId};
use neon_nir::{Constant, IntPredicate, Type};

use crate::ast::{self, BinaryOp, StatementKind};
use crate::check::{
    Builtin, Checker, Entity, Result, check_count, check_values, constant, location,
};
use crate::error::Position;
use crate::helpers::assign;
use crate::lists::{add, compare, int, local};
use crate::places::Place;
use crate::types::{GoType, Value};
use crate::values::{Operand, OperandKind, convert, value_of};

/// A loop or switch that `break` can leave.
pub(crate) struct Target {
    id: LoopId,
    label: Option<String>,
    is_loop: bool,
}

/// A name before `:=`.
enum Definition {
    New(ast::Name),
    /// A variable of the same block, or `_`.
    Existing(Place),
}

impl Checker<'_> {
    pub(crate) fn statements(
        &mut self,
        statements: &[ast::Statement],
        output: &mut Vec<hir::Statement>,
    ) -> Result<()> {
        for statement in statements {
            self.statement(statement, None, output)?;
        }
        Ok(())
    }

    /// Checks statements that have a scope of their own.
    pub(crate) fn block(&mut self, statements: &[ast::Statement]) -> Result<Vec<hir::Statement>> {
        self.frame.scopes.push(HashMap::new());
        let mut output = Vec::new();
        self.statements(statements, &mut output)?;
        self.frame.scopes.pop();
        Ok(output)
    }

    pub(crate) fn statement(
        &mut self,
        statement: &ast::Statement,
        label: Option<&str>,
        output: &mut Vec<hir::Statement>,
    ) -> Result<()> {
        let position = statement.position;
        match &statement.kind {
            StatementKind::Empty => {}
            StatementKind::Expression(value) => self.call_statement(value, output)?,
            StatementKind::Constants(specs) => {
                for spec in specs {
                    check_count(spec)?;
                    let values =
                        (0..spec.names.len()).map(|index| self.constant_value(spec, index));
                    let values = values.collect::<Result<Vec<_>>>()?;
                    for (name, (ty, value)) in spec.names.iter().zip(values) {
                        self.declare(name, Entity::Constant(ty, value))?;
                    }
                }
            }
            StatementKind::Variables(specs) => {
                for spec in specs {
                    self.variables(spec, output)?;
                }
            }
            StatementKind::Types(specs) => {
                for spec in specs {
                    self.local_type(spec)?;
                }
            }
            StatementKind::Define(targets, values) => {
                self.define(position, targets, values, output)?;
            }
            StatementKind::Assign(targets, values) => {
                let places = targets
                    .iter()
                    .map(|target| self.place(target, false, output));
                let places = places.collect::<Result<Vec<_>>>()?;
                let values = self.operands_for(places.len(), values)?;
                check_values(position, places.len(), values.len())?;
                let mut converted = Vec::new();
                for (value, place) in values.into_iter().zip(&places) {
                    converted.push(match self.place_type(place) {
                        Some(ty) => self.assignable(value, ty, "assignment")?,
                        None => self.stored(value)?,
                    });
                }
                let values = self.all_parts(converted, output);
                for (place, value) in places.into_iter().zip(values) {
                    self.store(place, value, output);
                }
            }
            StatementKind::Update(target, op, value) => {
                let place = self.place(target, true, output)?;
                let old = self.load(&place, output);
                let old = Operand {
                    position: target.position,
                    ..old
                };
                let old = match old.kind {
                    // The new value is computed before the variable changes, but only once.
                    OperandKind::Object(_) => {
                        let ty = old.ty;
                        let parts = self.detach(old, output);
                        self.operand(ty, parts)
                    }
                    _ => old,
                };
                let value = self.expression(value)?;
                let ty = old.ty;
                let new = self.binary(position, *op, old, value)?;
                let new = self.assignable(new, ty, "assignment")?;
                let new = self.by_value(new);
                self.store(place, new, output);
            }
            StatementKind::Range(range) => {
                return range
                    .value
                    .position
                    .semantic("range is only allowed in a for statement");
            }
            StatementKind::Block(statements) => {
                let block = self.block(statements)?;
                output.push(hir::Statement::Block(block));
            }
            StatementKind::If(statement) => self.if_statement(statement, output)?,
            StatementKind::For(statement) => self.for_statement(statement, label, output)?,
            StatementKind::Switch(statement) => self.switch_statement(statement, label, output)?,
            StatementKind::Labeled(name, statement) => {
                let entry = (name.position, false);
                if name.text != "_" && self.frame.labels.insert(name.text.clone(), entry).is_some()
                {
                    let message = format!("label {} already defined", name.text);
                    return name.position.semantic(message);
                }
                self.statement(statement, Some(&name.text), output)?;
            }
            StatementKind::Break(label) => {
                let id = self.target(position, label.as_ref(), false)?;
                output.push(hir::Statement::Break(id));
            }
            StatementKind::Continue(label) => {
                let id = self.target(position, label.as_ref(), true)?;
                output.push(hir::Statement::Continue(id));
            }
            StatementKind::Fallthrough => {
                return position.semantic("fallthrough statement out of place");
            }
            StatementKind::Return(values) => self.return_statement(position, values, output)?,
            StatementKind::Defer(call) => self.defer_statement(call, output)?,
            StatementKind::Go(call) => self.go_statement(call, output)?,
            StatementKind::Send(channel, value) => {
                self.send_statement(position, channel, value, output)?;
            }
            StatementKind::Select(clauses) if !clauses.is_empty() => {
                self.select_statement(position, clauses, label, output)?;
            }
            StatementKind::Select(_) => {
                let call = self.call_library(position, "waitForever", Vec::new())?;
                output.extend([call, hir::Statement::Unreachable]);
            }
            StatementKind::TypeSwitch(statement) => self.type_switch(statement, label, output)?,
        }
        Ok(())
    }

    // Variables

    fn variables(
        &mut self,
        spec: &ast::VariableSpec,
        output: &mut Vec<hir::Statement>,
    ) -> Result<()> {
        let ty = spec.ty.as_ref();
        let ty = ty.map(|ty| self.ty(ty)).transpose()?;
        if let (Some(ty), true) = (ty, spec.values.is_empty()) {
            for name in &spec.names {
                let zero = self.zero(ty);
                self.declare_variable(name, ty, zero, output)?;
            }
            return Ok(());
        }
        // The names are only known after the declaration.
        let start = spec.names[0].position;
        let values = self.initial_values(start, spec.names.len(), ty, &spec.values)?;
        let types: Vec<GoType> = values.iter().map(|value| value.ty).collect();
        let values = self.all_parts(values, output);
        for ((name, ty), parts) in spec.names.iter().zip(types).zip(values) {
            self.declare_variable(name, ty, parts, output)?;
        }
        Ok(())
    }

    /// Checks the initial values of variables, which have a type unless it follows from the
    /// values.
    pub(crate) fn initial_values(
        &mut self,
        position: Position,
        count: usize,
        ty: Option<GoType>,
        values: &[ast::Expression],
    ) -> Result<Vec<Operand>> {
        let values = self.operands_for(count, values)?;
        check_values(position, count, values.len())?;
        let values = values.into_iter().map(|value| match ty {
            Some(ty) => self.assignable(value, ty, "variable declaration"),
            None => self.stored(value),
        });
        values.collect()
    }

    /// Gives a value the type that a variable with it has.
    pub(crate) fn stored(&mut self, value: Operand) -> Result<Operand> {
        if value.ty == GoType::Nil {
            return value.position.semantic("use of untyped nil in assignment");
        }
        let ty = value.ty.default();
        self.assignable(value, ty, "assignment")
    }

    fn define(
        &mut self,
        position: Position,
        targets: &[ast::Expression],
        values: &[ast::Expression],
        output: &mut Vec<hir::Statement>,
    ) -> Result<()> {
        let names = self.new_names(position, targets, output)?;
        let values = self.operands_for(targets.len(), values)?;
        check_values(position, targets.len(), values.len())?;
        let mut converted = Vec::new();
        for (value, target) in values.into_iter().zip(&names) {
            converted.push(match target {
                Definition::Existing(place) if self.place_type(place).is_some() => {
                    let ty = self.place_type(place).unwrap_or(value.ty);
                    self.assignable(value, ty, "assignment")?
                }
                _ => self.stored(value)?,
            });
        }
        let types: Vec<GoType> = converted.iter().map(|value| value.ty).collect();
        let values = self.all_parts(converted, output);
        for ((target, ty), parts) in names.into_iter().zip(types).zip(values) {
            match target {
                Definition::New(name) => {
                    self.declare_variable(&name, ty, parts, output)?;
                }
                Definition::Existing(place) => self.store(place, parts, output),
            }
        }
        Ok(())
    }

    /// Finds out which names before `:=` are new, at least one of which must be.
    fn new_names(
        &mut self,
        position: Position,
        targets: &[ast::Expression],
        output: &mut Vec<hir::Statement>,
    ) -> Result<Vec<Definition>> {
        let mut seen = HashSet::new();
        let mut names = Vec::new();
        for target in targets {
            let ast::ExpressionKind::Name(text) = &target.kind else {
                return target.position.semantic("non-name on left side of :=");
            };
            if text != "_" && !seen.insert(text) {
                let message = format!("{text} repeated on left side of :=");
                return target.position.semantic(message);
            }
            let scope = self.frame.scopes.last();
            let is_known = scope.is_some_and(|scope| scope.contains_key(text));
            names.push(if text == "_" || is_known {
                Definition::Existing(self.place(target, false, output)?)
            } else {
                let text = text.clone();
                let position = target.position;
                Definition::New(ast::Name { text, position })
            });
        }
        if names
            .iter()
            .all(|name| matches!(name, Definition::Existing(_)))
        {
            return position.semantic("no new variables on left side of :=");
        }
        Ok(names)
    }

    // Calls

    fn call_statement(
        &mut self,
        value: &ast::Expression,
        output: &mut Vec<hir::Statement>,
    ) -> Result<()> {
        let mut call = value;
        while let ast::ExpressionKind::Group(inner) = &call.kind {
            call = inner;
        }
        if let ast::ExpressionKind::Call(callee, arguments, is_spread) = &call.kind {
            if self.package_member(callee)?.as_deref() == Some("fmtPrintln") && !is_spread {
                let position = call.position;
                let arguments = if arguments.is_empty() {
                    Vec::new()
                } else {
                    self.operands(arguments)?
                };
                if arguments
                    .iter()
                    .all(|value| value.ty == GoType::Nil || self.is_plain(value.ty))
                {
                    return self.print_line(position, arguments, output);
                }
                let function = self.package_function(position, "fmtPrintln")?;
                let signature = self.functions[function].clone();
                let parts = self.arguments_of(position, &signature, arguments, false)?;
                let mut call = self.invoke(position, function, parts);
                call.location = Some(location(position));
                output.push(hir::Statement::Expression(call));
                return Ok(());
            }
            let mut name = &**callee;
            while let ast::ExpressionKind::Group(inner) = &name.kind {
                name = inner;
            }
            if let ast::ExpressionKind::Name(name) = &name.kind {
                match self.lookup(name) {
                    Some(Entity::Builtin(Builtin::Panic)) => {
                        return self.panic_statement(call.position, arguments, output);
                    }
                    Some(Entity::Builtin(Builtin::Delete)) => {
                        return self.delete(call.position, arguments, output);
                    }
                    Some(Entity::Builtin(Builtin::Clear)) => {
                        return self.clear(call.position, arguments, output);
                    }
                    Some(Entity::Builtin(Builtin::Close)) => {
                        let (function, parts) = self.close(call.position, arguments)?;
                        let call = self.invoke(call.position, function, parts);
                        output.push(hir::Statement::Expression(call));
                        return Ok(());
                    }
                    Some(Entity::Builtin(Builtin::Recover)) if arguments.is_empty() => {
                        let value = self.recover(call.position)?;
                        let parts = self.parts_of(value).into_iter();
                        output.extend(parts.map(hir::Statement::Expression));
                        return Ok(());
                    }
                    _ => {}
                }
            }
            if let Some((_, call)) =
                self.function_call(call.position, callee, arguments, *is_spread)?
            {
                output.push(hir::Statement::Expression(call));
                return Ok(());
            }
        }
        if let ast::ExpressionKind::Receive(channel) = &call.kind {
            output.push(self.receive_statement(call.position, channel)?);
            return Ok(());
        }
        let operand = self.expression(value)?;
        if let ast::ExpressionKind::Call(callee, ..) = &call.kind
            && let ast::ExpressionKind::Name(name) = &callee.kind
            && let Some(Entity::Builtin(Builtin::Copy)) = self.lookup(name)
        {
            output.push(hir::Statement::Expression(value_of(operand)));
            return Ok(());
        }
        let message = format!(
            "a value of type {} is not used",
            self.types.name(operand.ty)
        );
        value.position.semantic(message)
    }

    /// Prints values that need no functions of the library.
    fn print_line(
        &mut self,
        position: Position,
        arguments: Vec<Operand>,
        output: &mut Vec<hir::Statement>,
    ) -> Result<()> {
        // All arguments are evaluated before anything is printed.
        let mut values = Vec::new();
        for value in arguments {
            let ty = value.ty.default();
            let mut value = self.assignable(value, ty, "argument to fmt.Println")?;
            if ty == GoType::Nil {
                value.kind = OperandKind::Constant(Value::Text(b"<nil>".to_vec()));
            } else if !value.is_constant() {
                let parts = self.detach(value, output);
                value = self.operand(ty, parts);
            }
            values.push(value);
        }
        // Text that is known now is printed together.
        let mut text = Vec::new();
        for (index, value) in values.into_iter().enumerate() {
            if index > 0 {
                text.push(b' ');
            }
            match value.kind {
                OperandKind::Constant(Value::Text(bytes)) => text.extend(bytes),
                OperandKind::Constant(Value::Bool(value)) => {
                    text.extend(value.to_string().into_bytes());
                }
                _ => {
                    print_text(position, &mut text, output);
                    let ty = value.ty.basic();
                    let mut parts = self.parts_of(value);
                    output.push(match (ty, parts.pop()) {
                        (ty, Some(part)) if ty.is_scalar() => print_scalar(ty, part),
                        (_, last) => {
                            parts.extend(last);
                            runtime_call(position, &runtime::PRINT_BYTES, parts)
                        }
                    });
                }
            }
        }
        text.push(b'\n');
        print_text(position, &mut text, output);
        Ok(())
    }

    fn return_statement(
        &mut self,
        position: Position,
        values: &[ast::Expression],
        output: &mut Vec<hir::Statement>,
    ) -> Result<()> {
        let types = self.frame.results.clone();
        let variables = self.frame.result_variables.clone();
        let mut parts = Vec::new();
        if values.is_empty() && !types.is_empty() {
            if variables.is_empty() {
                return position.semantic("not enough return values");
            }
            for (name, entity) in variables {
                let id = |entity: &Entity| match entity {
                    Entity::Variable(id, _) | Entity::Boxed(id, _) => Some(*id),
                    _ => None,
                };
                if name != "_" && self.lookup(&name).as_ref().and_then(id) != id(&entity) {
                    let message = format!("result parameter {name} not in scope at return");
                    return position.semantic(message);
                }
                if self.frame.deferring.is_some() {
                    continue;
                }
                let place = match entity {
                    Entity::Boxed(id, ty) => self.boxed_place(id, ty),
                    Entity::Variable(id, ty) => Place::Variable(id, ty),
                    _ => continue,
                };
                let result = self.load(&place, output);
                parts.extend(self.detach(result, output));
            }
        } else {
            let values = self.operands(values)?;
            if values.len() != types.len() {
                let what = if values.len() < types.len() {
                    "not enough"
                } else {
                    "too many"
                };
                return position.semantic(format!("{what} return values"));
            }
            let mut converted = Vec::new();
            for (value, ty) in values.into_iter().zip(types) {
                converted.push(self.assignable(value, ty, "return statement")?);
            }
            let values = self.all_parts(converted, output);
            if let Some(deferring) = self.frame.deferring {
                self.leave_deferring(deferring, Some(values), output);
                return Ok(());
            }
            parts.extend(values.into_iter().flatten());
        }
        if let Some(deferring) = self.frame.deferring {
            self.leave_deferring(deferring, None, output);
            return Ok(());
        }
        if parts.len() > 1 {
            // Nothing may happen between assigning the global variables and returning.
            let kept = parts.into_iter().map(|part| self.keep(part, output));
            parts = kept.collect();
        }
        let mut parts = parts.into_iter();
        let first = parts.next();
        for (index, part) in parts.enumerate() {
            let ty = part.ty;
            let global = self.result_global(index + 1, ty.unwrap_or(Type::I64));
            output.push(hir::Statement::Expression(hir::Expression {
                ty,
                kind: ExpressionKind::AssignGlobal(global, Box::new(part)),
                location: None,
            }));
        }
        output.push(hir::Statement::Return(first));
        Ok(())
    }

    // Control flow

    fn condition(&mut self, condition: &ast::Expression) -> Result<hir::Expression> {
        let value = self.expression(condition)?;
        if self.types.underlying(value.ty) != GoType::Bool {
            let message = format!(
                "a condition of type {} must be boolean",
                self.types.name(value.ty)
            );
            return condition.position.semantic(message);
        }
        Ok(value_of(value))
    }

    fn if_statement(
        &mut self,
        statement: &ast::If,
        output: &mut Vec<hir::Statement>,
    ) -> Result<()> {
        self.frame.scopes.push(HashMap::new());
        let mut statements = Vec::new();
        if let Some(init) = &statement.init {
            self.statement(init, None, &mut statements)?;
        }
        let condition = self.condition(&statement.condition)?;
        let then_body = self.block(&statement.then_body)?;
        let mut else_body = Vec::new();
        if let Some(otherwise) = &statement.otherwise {
            self.statement(otherwise, None, &mut else_body)?;
        }
        self.frame.scopes.pop();
        statements.push(hir::Statement::If {
            condition,
            then_body,
            else_body,
        });
        output.push(hir::Statement::Block(statements));
        Ok(())
    }

    fn for_statement(
        &mut self,
        statement: &ast::For,
        label: Option<&str>,
        output: &mut Vec<hir::Statement>,
    ) -> Result<()> {
        self.frame.scopes.push(HashMap::new());
        let mut statements = Vec::new();
        if let Some(init) = &statement.init {
            if let StatementKind::Range(range) = &init.kind {
                self.range_statement(range, &statement.body, label, &mut statements)?;
                self.frame.scopes.pop();
                output.push(hir::Statement::Block(statements));
                return Ok(());
            }
            self.statement(init, None, &mut statements)?;
        }
        let condition = statement.condition.as_ref();
        let condition = condition.map(|condition| self.condition(condition));
        let condition = condition.transpose()?;
        let mut update = Vec::new();
        self.renew_variables(&mut update);
        if let Some(post) = &statement.post {
            self.statement(post, None, &mut update)?;
        }
        let id = self.new_loop();
        self.frame.targets.push(Target {
            id,
            label: label.map(str::to_owned),
            is_loop: true,
        });
        let body = self.block(&statement.body)?;
        self.frame.targets.pop();
        self.frame.scopes.pop();
        statements.push(hir::Statement::Loop(hir::Loop {
            id,
            condition,
            is_condition_last: false,
            body,
            update,
        }));
        output.push(hir::Statement::Block(statements));
        Ok(())
    }

    /// Gives the variables of a loop new objects for the next iteration, since something can
    /// still refer to those of the last one.
    fn renew_variables(&mut self, output: &mut Vec<hir::Statement>) {
        let scope = self.frame.scopes.last();
        let mut variables: Vec<_> = scope
            .into_iter()
            .flat_map(HashMap::values)
            .filter_map(|entity| match entity {
                Entity::Boxed(id, ty) => Some((*id, *ty, true)),
                Entity::Variable(id, ty) => Some((*id, *ty, false)),
                _ => None,
            })
            .collect();
        variables.sort_unstable_by_key(|(id, ..)| *id);
        for (id, ty, is_boxed) in variables {
            if !is_boxed && !self.types.is_compound(ty) {
                continue;
            }
            let place = if is_boxed {
                self.boxed_place(id, ty)
            } else {
                Place::Variable(id, ty)
            };
            let value = self.load(&place, output);
            let parts = self.by_value(value);
            let mut parts = self.settle(parts, output);
            if is_boxed {
                parts = vec![self.in_object(ty, parts, output)];
            }
            for (index, part) in parts.into_iter().enumerate() {
                output.push(assign(hir::LocalId(id.0 + index), part));
            }
        }
    }

    /// Runs statements for each number, element or character.
    fn range_statement(
        &mut self,
        range: &ast::Range,
        body: &[ast::Statement],
        label: Option<&str>,
        output: &mut Vec<hir::Statement>,
    ) -> Result<()> {
        let position = range.value.position;
        let mut value = self.expression(&range.value)?;
        if let (GoType::Parameter(_), Some(core)) = (value.ty, self.types.core(value.ty)) {
            value = if core.is_scalar() {
                self.open_result(position, core)
            } else {
                Operand { ty: core, ..value }
            };
        }
        if range.targets.len() <= 2 && self.types.entry(value.ty).is_some() {
            return self.range_map(range, value, body, label, output);
        }
        if self.types.channel(value.ty).is_some() {
            return self.range_channel(range, value, body, label, output);
        }
        if self.types.signature(value.ty).is_some() {
            return position.unsupported("`range` over functions");
        }
        let mut ty = value.ty;
        if let Some(target) = self.types.target(ty)
            && self.types.length(target).is_some()
        {
            // The elements are read from the array itself, which is not copied.
            ty = target;
            let has_values = range.targets.len() > 1;
            if has_values {
                value = self.follow_array(value, output);
            }
            value.ty = target;
            value.is_addressable = false;
        }
        let is_text = ty.basic() == GoType::String;
        let [key_target, value_target] = [0, 1].map(|index| {
            let target = range.targets.get(index);
            target
                .filter(|target| !matches!(&target.kind, ast::ExpressionKind::Name(n) if n == "_"))
        });
        if range.targets.len() > 2 {
            let position = range.targets[2].position;
            return position.semantic("range clause permits at most two iteration variables");
        }
        let element = self.types.element(ty);
        if element.is_none() && (!ty.is_integer() && !ty.is_untyped()) {
            let ty = self.types.name(ty);
            return position.semantic(format!("cannot range over a value of type {ty}"));
        }
        if element.is_none() && range.targets.len() > 1 {
            let message = "range over a number permits only one iteration variable";
            return range.targets[1].position.semantic(message);
        }

        // What is counted up to, and the parts of the list.
        let mut key_ty = GoType::Int;
        let mut parts = Vec::new();
        let end = if element.is_some() {
            if self.types.length(ty).is_some() && value_target.is_none() {
                // Only the length matters, so nothing is copied.
                value.is_addressable = false;
            }
            // Elements of slices can change during the loop, but not those of arrays.
            parts = self.detach(value, output);
            match self.types.length(ty) {
                Some(length) => int(length),
                None => parts[2].clone(),
            }
        } else {
            key_ty = ty.default();
            if ty.is_untyped()
                && !range.is_definition
                && let Some(target) = key_target
            {
                // The number gets the type of the variable.
                let place = self.place(target, false, &mut Vec::new())?;
                key_ty = self.place_type(&place).unwrap_or(key_ty);
            }
            let value = self.assignable(value, key_ty, "range clause")?;
            if !key_ty.is_integer() {
                return position.semantic(format!("cannot range over a value of type {key_ty}"));
            }
            self.keep(value_of(value), output)
        };

        let count_ty = key_ty.nir();
        let one = constant(key_ty.constant(&1.into()));
        let key = self.temporary(count_ty);
        let zero = constant(key_ty.constant(&0.into()));
        output.push(hir::Statement::Declare(key, Some(zero)));
        let key_value = local(key, count_ty);
        let next = self.temporary(count_ty);
        if is_text {
            output.push(hir::Statement::Declare(next, None));
        }

        let id = self.new_loop();
        self.frame.targets.push(Target {
            id,
            label: label.map(str::to_owned),
            is_loop: true,
        });
        self.frame.scopes.push(HashMap::new());
        let mut statements = Vec::new();
        let mut current = vec![self.operand(key_ty, vec![key_value.clone()])];
        if is_text {
            let (character, after) = self.decode(&parts, key_value.clone(), &mut statements);
            statements.push(assign(next, after));
            current.push(self.operand(GoType::Int32, vec![character]));
        } else if let (Some(element), Some(_)) = (element, value_target) {
            let start = match self.types.length(ty) {
                Some(_) => int(0),
                None => parts[1].clone(),
            };
            let index = add(start, key_value.clone());
            let array = parts[0].clone();
            let parts = self.element(array, index, element, &mut statements);
            current.push(Operand {
                is_addressable: true,
                ..self.operand(element, parts)
            });
        }
        self.bind_range(range, current, "range clause", &mut statements)?;
        statements.push(hir::Statement::Block(self.block(body)?));
        self.frame.scopes.pop();
        self.frame.targets.pop();

        let update = if is_text {
            assign(key, local(next, count_ty))
        } else {
            let sum = crate::helpers::binary(neon_nir::BinaryOp::Add, key_value.clone(), one);
            assign(key, sum)
        };
        let predicate = if key_ty.is_unsigned() {
            IntPredicate::Ult
        } else {
            IntPredicate::Slt
        };
        output.push(hir::Statement::Loop(hir::Loop {
            id,
            condition: Some(compare(predicate, key_value, end)),
            is_condition_last: false,
            body: statements,
            update: vec![update],
        }));
        Ok(())
    }

    pub(crate) fn push_target(&mut self, id: LoopId, label: Option<&str>) {
        self.frame.targets.push(Target {
            id,
            label: label.map(str::to_owned),
            is_loop: false,
        });
    }

    /// Gives the current values to the variables of a `range` clause.
    /// Gives the variables of a `range`, or of a case in a `select`, their values.
    pub(crate) fn bind_range(
        &mut self,
        range: &ast::Range,
        values: Vec<Operand>,
        context: &str,
        output: &mut Vec<hir::Statement>,
    ) -> Result<()> {
        let position = range.value.position;
        let mut new = Vec::new();
        for (target, value) in range.targets.iter().zip(values) {
            if matches!(&target.kind, ast::ExpressionKind::Name(name) if name == "_") {
                continue;
            }
            if !range.is_definition {
                let place = self.place(target, false, output)?;
                let ty = self.place_type(&place).unwrap_or(value.ty.default());
                let position = target.position;
                let value = Operand { position, ..value };
                let value = self.assignable(value, ty, context)?;
                let parts = self.by_value(value);
                self.store(place, parts, output);
                continue;
            }
            let ast::ExpressionKind::Name(text) = &target.kind else {
                return target.position.semantic("non-name on left side of :=");
            };
            let name = ast::Name {
                text: text.clone(),
                position: target.position,
            };
            if new.contains(&name.text) {
                let message = format!("{text} repeated on left side of :=");
                return target.position.semantic(message);
            }
            new.push(name.text.clone());
            let ty = value.ty;
            let parts = self.by_value(value);
            self.declare_variable(&name, ty, parts, output)?;
        }
        if range.is_definition && new.is_empty() {
            return position.semantic("no new variables on left side of :=");
        }
        Ok(())
    }

    pub(crate) fn push_switch(&mut self, id: LoopId, label: Option<&str>) {
        self.frame.targets.push(Target {
            id,
            label: label.map(str::to_owned),
            is_loop: false,
        });
    }

    pub(crate) fn push_loop(&mut self, id: LoopId, label: Option<&str>) {
        self.frame.targets.push(Target {
            id,
            label: label.map(str::to_owned),
            is_loop: true,
        });
    }

    /// Finds the loop or switch that a `break` or `continue` refers to.
    fn target(
        &mut self,
        position: Position,
        label: Option<&ast::Name>,
        is_continue: bool,
    ) -> Result<LoopId> {
        let word = if is_continue { "continue" } else { "break" };
        let Some(label) = label else {
            let mut targets = self.frame.targets.iter().rev();
            return match targets.find(|target| target.is_loop || !is_continue) {
                Some(target) => Ok(target.id),
                None if is_continue => position.semantic("continue is not in a loop"),
                None => position.semantic("break is not in a loop or switch"),
            };
        };
        let Some((_, is_used)) = self.frame.labels.get_mut(&label.text) else {
            let message = format!("{word} label not defined: {}", label.text);
            return label.position.semantic(message);
        };
        *is_used = true;
        let mut targets = self.frame.targets.iter().rev();
        match targets.find(|target| target.label.as_ref() == Some(&label.text)) {
            Some(target) if target.is_loop || !is_continue => Ok(target.id),
            _ => {
                let message = format!("invalid {word} label {}", label.text);
                label.position.semantic(message)
            }
        }
    }

    fn switch_statement(
        &mut self,
        statement: &ast::Switch,
        label: Option<&str>,
        output: &mut Vec<hir::Statement>,
    ) -> Result<()> {
        self.frame.scopes.push(HashMap::new());
        let mut statements = Vec::new();
        if let Some(init) = &statement.init {
            self.statement(init, None, &mut statements)?;
        }
        let mut tag = None;
        if let Some(value) = &statement.tag {
            let value = self.expression(value)?;
            let mut value = self.stored(value)?;
            if !value.is_constant() {
                let ty = value.ty;
                let parts = self.detach(value, &mut statements);
                value = self.operand(ty, parts);
            }
            tag = Some(value);
        }

        let mut cases = self.cases(statement, tag.as_ref())?;
        let value = match (tag, constant_labels(&cases)) {
            // Comparing with numbers needs no statements.
            (
                Some(Operand {
                    kind: OperandKind::Value(value),
                    ty,
                    ..
                }),
                Some(labels),
            ) if ty.is_integer() => {
                for (case, labels) in cases.iter_mut().zip(labels) {
                    case.labels = labels;
                }
                value
            }
            _ => self.choose_case(&mut cases, &mut statements),
        };

        let id = self.new_loop();
        self.frame.targets.push(Target {
            id,
            label: label.map(str::to_owned),
            is_loop: false,
        });
        let mut output_cases = Vec::new();
        for (index, (clause, case)) in statement.clauses.iter().zip(cases).enumerate() {
            let mut body = &clause.body[..];
            let mut falls_through = false;
            if let Some((last, others)) = body.split_last()
                && matches!(last.kind, StatementKind::Fallthrough)
            {
                if index + 1 == statement.clauses.len() {
                    let message = "cannot fallthrough final case in switch";
                    return last.position.semantic(message);
                }
                body = others;
                falls_through = true;
            }
            let mut body = self.block(body)?;
            if !falls_through {
                body.push(hir::Statement::Break(id));
            }
            output_cases.push(hir::Case {
                labels: case.labels,
                is_default: clause.values.is_empty(),
                body,
            });
        }
        self.frame.targets.pop();
        self.frame.scopes.pop();
        statements.push(hir::Statement::Switch(hir::Switch {
            id,
            value,
            cases: output_cases,
        }));
        output.push(hir::Statement::Block(statements));
        Ok(())
    }

    /// Checks the values of all cases. Without a tag, they are conditions.
    fn cases(&mut self, statement: &ast::Switch, tag: Option<&Operand>) -> Result<Vec<Case>> {
        let mut seen = HashSet::new();
        let mut cases = Vec::new();
        for clause in &statement.clauses {
            let mut case = Case::default();
            for value in &clause.values {
                let position = value.position;
                let Some(tag) = tag else {
                    let condition = self.condition(value)?;
                    case.conditions.push((None, condition));
                    continue;
                };
                let mut value = self.expression(value)?;
                if value.ty.is_untyped() && tag.ty.is_numeric() {
                    value = convert(self, value, tag.ty, "switch case")?;
                }
                if value.ty == GoType::UntypedString && tag.ty.basic() == GoType::String {
                    value.ty = tag.ty;
                }
                let constant = match &value.kind {
                    OperandKind::Constant(constant) => Some(constant.clone()),
                    _ => None,
                };
                if let Some(constant) = &constant
                    && value.ty == tag.ty
                    && tag.ty.basic() != GoType::Bool
                    && !seen.insert(constant.clone())
                {
                    let message = format!("duplicate case {constant} in expression switch");
                    return position.semantic(message);
                }
                let label = match &constant {
                    Some(Value::Number(number)) => Some(tag.ty.constant(number)),
                    _ => None,
                };
                let equal = self.binary(position, BinaryOp::Equal, tag.clone(), value)?;
                case.conditions.push((label, value_of(equal)));
            }
            cases.push(case);
        }
        Ok(cases)
    }

    /// Evaluates the conditions of all cases in order until one is true, and returns its
    /// position, which becomes the label of the case.
    fn choose_case(
        &mut self,
        cases: &mut [Case],
        output: &mut Vec<hir::Statement>,
    ) -> hir::Expression {
        let index_constant = |index: usize| {
            let index = i32::try_from(index).unwrap_or(i32::MAX);
            constant(Constant::I32(index))
        };
        let chosen = self.temporary(Type::I32);
        let none = constant(Constant::I32(-1));
        output.push(hir::Statement::Declare(chosen, Some(none)));
        // Leaving this is how the first true condition skips the others.
        let id = self.new_loop();
        let mut body = Vec::new();
        for (index, case) in cases.iter_mut().enumerate() {
            for (_, condition) in std::mem::take(&mut case.conditions) {
                body.push(hir::Statement::If {
                    condition,
                    then_body: vec![
                        assign(chosen, index_constant(index)),
                        hir::Statement::Break(id),
                    ],
                    else_body: Vec::new(),
                });
            }
            case.labels = vec![Constant::I32(i32::try_from(index).unwrap_or(i32::MAX))];
        }
        output.push(hir::Statement::Switch(hir::Switch {
            id,
            value: index_constant(0),
            cases: vec![hir::Case {
                labels: Vec::new(),
                is_default: true,
                body,
            }],
        }));
        hir::Expression {
            ty: Some(Type::I32),
            kind: ExpressionKind::Local(chosen),
            location: None,
        }
    }
}

/// The values of a case in a switch.
#[derive(Default)]
struct Case {
    /// Whether each value matches, with the value itself if it is a constant number.
    conditions: Vec<(Option<Constant>, hir::Expression)>,
    labels: Vec<Constant>,
}

/// Returns the values of each case if all of them are constant numbers.
fn constant_labels(cases: &[Case]) -> Option<Vec<Vec<Constant>>> {
    let labels = |case: &Case| case.conditions.iter().map(|(label, _)| *label).collect();
    cases.iter().map(labels).collect()
}

/// Calls a runtime function that returns nothing.
pub(crate) fn runtime_call(
    position: Position,
    function: &'static RuntimeFunction,
    arguments: Vec<hir::Expression>,
) -> hir::Statement {
    hir::Statement::Expression(hir::Expression {
        ty: None,
        kind: ExpressionKind::RuntimeCall(function, arguments),
        location: Some(location(position)),
    })
}

/// The address and the length of text.
pub(crate) fn text_arguments(text: &[u8]) -> Vec<hir::Expression> {
    let address = hir::Expression {
        ty: Some(Type::Ptr),
        kind: ExpressionKind::Data(text.to_vec()),
        location: None,
    };
    let length = i64::try_from(text.len()).unwrap_or(i64::MAX);
    vec![address, constant(Constant::I64(length))]
}

/// Prints text and clears it.
fn print_text(position: Position, text: &mut Vec<u8>, output: &mut Vec<hir::Statement>) {
    if !text.is_empty() {
        let arguments = text_arguments(text);
        output.push(runtime_call(position, &runtime::PRINT_TEXT, arguments));
        text.clear();
    }
}

fn print_scalar(ty: GoType, mut value: hir::Expression) -> hir::Statement {
    let (function, op, target) = match ty {
        GoType::Bool => (
            &runtime::PRINT_BOOL,
            Some(neon_nir::ConvertOp::ZExt),
            Type::I32,
        ),
        GoType::Float32 => (&runtime::GO_PRINT_F32, None, Type::F32),
        GoType::Float64 => (&runtime::GO_PRINT_F64, None, Type::F64),
        ty if ty.is_unsigned() => {
            let op = ty.conversion_to(GoType::Uint64);
            (&runtime::PRINT_U64, op, Type::I64)
        }
        ty => (
            &runtime::PRINT_I64,
            ty.conversion_to(GoType::Int64),
            Type::I64,
        ),
    };
    if let Some(op) = op {
        value = hir::Expression {
            ty: Some(target),
            kind: ExpressionKind::Convert(op, Box::new(value)),
            location: None,
        };
    }
    crate::lists::statement(ExpressionKind::RuntimeCall(function, vec![value]))
}

/// Whether control never reaches the end of statements, by the rules of the language.
pub(crate) fn list_terminates(statements: &[ast::Statement]) -> bool {
    let mut statements = statements.iter().rev();
    statements
        .find(|statement| !matches!(statement.kind, StatementKind::Empty))
        .is_some_and(|last| terminates(last, None))
}

fn terminates(statement: &ast::Statement, label: Option<&str>) -> bool {
    match &statement.kind {
        StatementKind::Return(_) => true,
        StatementKind::Select(clauses) => clauses
            .iter()
            .all(|clause| list_terminates(&clause.body) && !has_break(&clause.body, label, true)),
        // No program that gives this name another meaning is accepted.
        StatementKind::Expression(value) => {
            let mut value = value;
            while let ast::ExpressionKind::Group(inner) = &value.kind {
                value = inner;
            }
            matches!(&value.kind, ast::ExpressionKind::Call(callee, ..)
                if matches!(&callee.kind, ast::ExpressionKind::Name(name) if name == "panic"))
        }
        StatementKind::TypeSwitch(statement) => {
            let mut clauses = statement.clauses.iter();
            clauses.clone().any(|clause| clause.values.is_empty())
                && clauses.all(|clause| {
                    list_terminates(&clause.body) && !has_break(&clause.body, label, true)
                })
        }
        StatementKind::Block(statements) => list_terminates(statements),
        StatementKind::If(statement) => {
            let otherwise = statement.otherwise.as_ref();
            list_terminates(&statement.then_body)
                && otherwise.is_some_and(|otherwise| terminates(otherwise, None))
        }
        StatementKind::For(statement) => {
            let is_range = statement
                .init
                .as_ref()
                .is_some_and(|init| matches!(init.kind, StatementKind::Range(_)));
            !is_range && statement.condition.is_none() && !has_break(&statement.body, label, true)
        }
        StatementKind::Switch(statement) => {
            let mut clauses = statement.clauses.iter();
            clauses.clone().any(|clause| clause.values.is_empty())
                && clauses.all(|clause| {
                    let falls_through = clause
                        .body
                        .last()
                        .is_some_and(|last| matches!(last.kind, StatementKind::Fallthrough));
                    (falls_through || list_terminates(&clause.body))
                        && !has_break(&clause.body, label, true)
                })
        }
        StatementKind::Labeled(name, statement) => terminates(statement, Some(&name.text)),
        _ => false,
    }
}

/// Whether a `break` in statements leaves the loop or switch around them. Without a label, it
/// does so only if it is not within another one, which `is_direct` tells.
fn has_break(statements: &[ast::Statement], label: Option<&str>, is_direct: bool) -> bool {
    statements
        .iter()
        .any(|statement| breaks(statement, label, is_direct))
}

fn breaks(statement: &ast::Statement, label: Option<&str>, is_direct: bool) -> bool {
    match &statement.kind {
        StatementKind::Break(None) => is_direct,
        StatementKind::Break(Some(name)) => label == Some(&name.text),
        StatementKind::Block(statements) => has_break(statements, label, is_direct),
        StatementKind::If(statement) => {
            let otherwise = statement.otherwise.as_ref();
            has_break(&statement.then_body, label, is_direct)
                || otherwise.is_some_and(|otherwise| breaks(otherwise, label, is_direct))
        }
        StatementKind::For(statement) => has_break(&statement.body, label, false),
        StatementKind::Switch(statement) => {
            let mut clauses = statement.clauses.iter();
            clauses.any(|clause| has_break(&clause.body, label, false))
        }
        StatementKind::TypeSwitch(statement) => {
            let mut clauses = statement.clauses.iter();
            clauses.any(|clause| has_break(&clause.body, label, false))
        }
        StatementKind::Select(clauses) => {
            let mut clauses = clauses.iter();
            clauses.any(|clause| has_break(&clause.body, label, false))
        }
        StatementKind::Labeled(_, statement) => breaks(statement, label, is_direct),
        _ => false,
    }
}
