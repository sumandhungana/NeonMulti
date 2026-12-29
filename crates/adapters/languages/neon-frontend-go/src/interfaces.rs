//! Values in interfaces, and what depends on their types.
//!
//! The object for a value has a type of its own for each type of Go. Code that depends on the
//! type of a value compares it with all those that the program puts into interfaces.

use neon_hir as hir;
use neon_hir::{ExpressionKind, FunctionIndex};
use neon_nir::{Constant, HeapTypeId, IntPredicate, Type};

use crate::ast::{self, BinaryOp};
use crate::check::{Checker, Entity, Result, constant, location};
use crate::error::Position;
use crate::helpers::{Helper, assign};
use crate::lists::{compare, local, make, null, type_index, type_of};
use crate::places::Located;
use crate::selection::{Found, Selection};
use crate::types::{GoType, Method, Signature, Value};
use crate::values::{Operand, value_of};

impl Checker<'_> {
    // Which types have which methods

    /// The signature of what a selection finds, if that is a method.
    pub(crate) fn method_signature(
        &mut self,
        ty: GoType,
        selection: &Selection,
    ) -> Option<Signature> {
        match selection.found {
            Found::Field => None,
            Found::Method(method) => Some(self.functions[method].clone()),
            Found::Dynamic(method) => {
                let holder = self.holder(ty, selection);
                let methods = self.types.method_set(holder)?;
                Some(methods[method].signature.clone())
            }
        }
    }

    /// The type of what the path of a selection ends with.
    pub(crate) fn holder(&self, ty: GoType, selection: &Selection) -> GoType {
        selection.path.iter().fold(ty, |ty, step| {
            let ty = self.types.target(ty).unwrap_or(ty);
            self.types
                .fields(ty)
                .map_or(ty, |fields| fields[step.field].ty)
        })
    }

    /// Finds a method that values of a type have in interfaces.
    fn method_of(&mut self, ty: GoType, method: &Method) -> Option<Selection> {
        let selection = self.find(ty, &method.name).ok()?;
        if let Found::Method(index) = selection.found
            && self.needs_pointer(index)
            && !selection.has_pointer
        {
            return None;
        }
        let signature = self.method_signature(ty, &selection)?;
        (signature == method.signature).then_some(selection)
    }

    /// Returns the first method of an interface that a type lacks.
    pub(crate) fn missing_method(&mut self, ty: GoType, interface: GoType) -> Option<String> {
        let methods = self.types.methods(interface).unwrap_or_default().to_vec();
        if let Some(own) = self.types.methods(ty) {
            let missing = methods.iter().find(|method| !own.contains(method));
            return missing.map(|method| method.name.clone());
        }
        let missing = methods
            .into_iter()
            .find(|method| self.method_of(ty, method).is_none());
        missing.map(|method| method.name)
    }

    // Conversions

    /// Converts a value to an interface.
    pub(crate) fn interface_value(
        &mut self,
        value: Operand,
        interface: GoType,
        context: &str,
    ) -> Result<Operand> {
        let position = value.position;
        if value.ty == GoType::Nil {
            let parts = self.zero(interface);
            return Ok(self.operand_at(position, interface, parts));
        }
        if self.types.methods(value.ty).is_none() && value.ty != value.ty.default() {
            let ty = value.ty.default();
            let value = self.assignable(value, ty, context)?;
            return self.interface_value(value, interface, context);
        }
        if let Some(missing) = self.missing_method(value.ty, interface) {
            let (from, to) = (self.types.name(value.ty), self.types.name(interface));
            let message = format!(
                "cannot use a value of type {from} as {to} in {context}: missing method {missing}"
            );
            return position.semantic(message);
        }
        if self.types.methods(value.ty).is_some() {
            return Ok(Operand {
                ty: interface,
                ..value
            });
        }
        let mut output = Vec::new();
        let ty = value.ty;
        let parts = self.by_value(value);
        let parts = self.settle(parts, &mut output);
        let object = self.types.dynamic_object(ty);
        let new = make(Type::Ref(object), ExpressionKind::NewObject(object));
        let object = self.keep(new, &mut output);
        Self::write_fields(&object, 0, parts, &mut output);
        let any = Type::Ref(self.types.any_object());
        let value = make(any, ExpressionKind::Cast(Box::new(object)));
        let parts = Self::bundle(output, vec![value]);
        Ok(self.operand_at(position, interface, parts))
    }

    /// Returns the value of a type that an interface holds. The reference must have no effects.
    pub(crate) fn held_value(
        &mut self,
        value: &hir::Expression,
        ty: GoType,
        output: &mut Vec<hir::Statement>,
    ) -> Operand {
        let object = Type::Ref(self.types.dynamic_object(ty));
        let object = make(object, ExpressionKind::Cast(Box::new(value.clone())));
        let object = self.keep(object, output);
        let parts = self.read_fields(&object, 0, ty, output);
        // The value in the interface never changes, so arrays are copied.
        let value = Operand {
            is_addressable: true,
            ..self.operand(ty, parts)
        };
        let parts = self.by_value(value);
        let parts = self.settle(parts, output);
        self.operand(ty, parts)
    }

    /// Whether an interface holds a value of a type, or one with the methods of an interface.
    fn holds(&mut self, value: &hir::Expression, ty: GoType) -> hir::Expression {
        let value = Box::new(value.clone());
        let kind = if self.types.methods(ty).is_some() {
            let interface = self.types.underlying(ty);
            ExpressionKind::Call(self.helper(Helper::Implements(interface)), vec![*value])
        } else {
            ExpressionKind::InstanceOf(self.types.dynamic_object(ty), value)
        };
        make(Type::Bool, kind)
    }

    /// Checks that a value is an interface, and that it can hold a type.
    fn check_assertion(&mut self, value: &Operand, position: Position, ty: GoType) -> Result<()> {
        if self.types.methods(value.ty).is_none() {
            let ty = self.types.name(value.ty);
            let message = format!("a value of type {ty} is not an interface");
            return value.position.semantic(message);
        }
        if self.types.methods(ty).is_none()
            && let Some(missing) = self.missing_method(ty, value.ty)
        {
            let ty = self.types.name(ty);
            let message = format!("impossible type assertion: {ty} has no method {missing}");
            return position.semantic(message);
        }
        Ok(())
    }

    /// Checks `value.(type)`. Returns whether that succeeded as well, or ends with a panic if
    /// nobody asks for it.
    pub(crate) fn assertion(
        &mut self,
        position: Position,
        value: &ast::Expression,
        ty: &ast::Type,
        is_asked: bool,
    ) -> Result<Vec<Operand>> {
        let value = self.expression(value)?;
        let ty_position = ty.position;
        let ty = self.ty(ty)?;
        self.check_assertion(&value, ty_position, ty)?;
        let static_ty = value.ty;
        let mut output = Vec::new();
        let parts = self.parts_of(value);
        let parts = self.settle(parts, &mut output);
        let object = parts[0].clone();
        let holds = self.holds(&object, ty);
        let holds = self.keep(holds, &mut output);
        let is_interface = self.types.methods(ty).is_some();
        if !is_asked {
            let failure = self.assertion_failure(position, &object, static_ty, ty)?;
            output.push(hir::Statement::If {
                condition: holds,
                then_body: Vec::new(),
                else_body: failure,
            });
            let parts = if is_interface {
                parts
            } else {
                let value = self.held_value(&object, ty, &mut output);
                self.parts_of(value)
            };
            let parts = Self::bundle(output, parts);
            return Ok(vec![self.operand_at(position, ty, parts)]);
        }
        let zero = self.zero(ty);
        let first = self.locals("", ty);
        crate::check::declare_parts(first, zero, &mut output);
        let mut body = Vec::new();
        let found = if is_interface {
            parts
        } else {
            let value = self.held_value(&object, ty, &mut body);
            self.parts_of(value)
        };
        for (index, part) in found.into_iter().enumerate() {
            body.push(assign(hir::LocalId(first.0 + index), part));
        }
        output.push(hir::Statement::If {
            condition: holds.clone(),
            then_body: body,
            else_body: Vec::new(),
        });
        let parts = self.local_parts(first, ty);
        let parts = Self::bundle(output, parts);
        let ok = Operand::value(position, GoType::UntypedBool, holds);
        Ok(vec![self.operand_at(position, ty, parts), ok])
    }

    fn assertion_failure(
        &mut self,
        position: Position,
        object: &hir::Expression,
        static_ty: GoType,
        ty: GoType,
    ) -> Result<Vec<hir::Statement>> {
        let is_interface = self.types.methods(ty).is_some();
        let mut output = Vec::new();
        let mut arguments = vec![object.clone()];
        for name in [static_ty, ty].map(|ty| self.types.full_name(ty)) {
            arguments.extend(self.text(&name));
        }
        if is_interface {
            let interface = self.types.underlying(ty);
            let missing = self.helper(Helper::Missing(interface));
            let text = self.types.parts(GoType::String)[0];
            let call = make(text, ExpressionKind::Call(missing, vec![object.clone()]));
            let mut text = self.results(position, &[GoType::String], call);
            let text = text
                .pop()
                .map(|text| self.parts_of(text))
                .unwrap_or_default();
            arguments.extend(self.settle(text, &mut output));
        } else {
            arguments.extend(self.text(""));
        }
        arguments.push(constant(Constant::Bool(is_interface)));
        let function = self.library_function("panicAssertion")?;
        let call = self.invoke(position, function, arguments);
        output.push(hir::Statement::Expression(call));
        output.push(hir::Statement::Unreachable);
        Ok(output)
    }

    /// The parts of constant text.
    pub(crate) fn text(&mut self, text: &str) -> Vec<hir::Expression> {
        let value = Value::Text(text.as_bytes().to_vec());
        self.parts_of(Operand::constant(Position::LIBRARY, GoType::String, value))
    }

    // Type switches

    pub(crate) fn type_switch(
        &mut self,
        statement: &ast::TypeSwitch,
        label: Option<&str>,
        output: &mut Vec<hir::Statement>,
    ) -> Result<()> {
        self.frame.scopes.push(std::collections::HashMap::new());
        let mut statements = Vec::new();
        if let Some(init) = &statement.init {
            self.statement(init, None, &mut statements)?;
        }
        let value = self.expression(&statement.value)?;
        let static_ty = value.ty;
        let position = value.position;
        if self.types.methods(static_ty).is_none() {
            let ty = self.types.name(static_ty);
            return position.semantic(format!("a value of type {ty} is not an interface"));
        }
        let parts = self.detach(value, &mut statements);
        let object = parts[0].clone();
        let value = self.operand_at(position, static_ty, parts.clone());

        // The types of each clause, with `None` for `nil`.
        let mut seen = Vec::new();
        let mut clauses = Vec::new();
        for clause in &statement.clauses {
            let mut types = Vec::new();
            for source in &clause.values {
                let ty = match (&source.kind, self.as_type(source)?) {
                    (_, Some(ty)) => Some(ty),
                    (ast::ExpressionKind::Name(name), None)
                        if matches!(self.lookup(name), Some(Entity::Nil)) =>
                    {
                        None
                    }
                    (ast::ExpressionKind::Name(name), None) if self.lookup(name).is_none() => {
                        return self.unknown(name, source.position);
                    }
                    _ => {
                        return source
                            .position
                            .semantic("a case of a type switch must be a type");
                    }
                };
                if let Some(ty) = ty {
                    self.check_assertion(&value, source.position, ty)?;
                }
                // Different types in generic code can be the same one here.
                if seen.contains(&ty) && !self.is_in_instance() {
                    let name = ty.map_or("nil".to_owned(), |ty| self.types.name(ty));
                    let message = format!("duplicate case {name} in type switch");
                    return source.position.semantic(message);
                }
                seen.push(ty);
                types.push(ty);
            }
            clauses.push(types);
        }

        let id = self.new_loop();
        self.push_target(id, label);
        let mut is_used = false;
        let mut default = Vec::new();
        let mut cases = Vec::new();
        for (clause, types) in statement.clauses.iter().zip(clauses) {
            let mut condition = constant(Constant::Bool(false));
            for (index, &ty) in types.iter().enumerate() {
                let holds = match ty {
                    Some(ty) => self.holds(&object, ty),
                    None => {
                        let nil = null(object.ty.unwrap_or(Type::Ptr));
                        compare(IntPredicate::Eq, object.clone(), nil)
                    }
                };
                condition = if index == 0 {
                    holds
                } else {
                    let or = ExpressionKind::Or(Box::new(condition), Box::new(holds));
                    make(Type::Bool, or)
                };
            }
            self.frame.scopes.push(std::collections::HashMap::new());
            let mut body = Vec::new();
            let mut local = None;
            if let Some(name) = &statement.name {
                let value = match types[..] {
                    [Some(ty)] if self.types.methods(ty).is_none() => {
                        self.held_value(&object, ty, &mut body)
                    }
                    [Some(ty)] => self.operand(ty, parts.clone()),
                    _ => self.operand(static_ty, parts.clone()),
                };
                let ty = value.ty;
                let parts = self.parts_of(value);
                // Each clause has a variable of its own.
                let name = ast::Name {
                    text: name.text.clone(),
                    position: clause.position,
                };
                if let Entity::Variable(id, _) | Entity::Boxed(id, _) =
                    self.introduce(&name, ty, parts, &mut body)?
                {
                    self.frame.unused.insert(id, name.clone());
                    local = Some(id);
                }
            }
            if let Some(last) = clause.body.last()
                && matches!(last.kind, ast::StatementKind::Fallthrough)
            {
                return last.position.semantic("cannot fallthrough in type switch");
            }
            body.push(hir::Statement::Block(self.block(&clause.body)?));
            self.frame.scopes.pop();
            if let Some(id) = local {
                is_used |= self.frame.unused.remove(&id).is_none();
            }
            body.push(hir::Statement::Break(id));
            if types.is_empty() {
                default = body;
            } else {
                cases.push(hir::Statement::If {
                    condition,
                    then_body: body,
                    else_body: Vec::new(),
                });
            }
        }
        if let Some(name) = statement.name.as_ref().filter(|_| !is_used) {
            if name.text == "_" {
                return name.position.semantic("no new variable on left side of :=");
            }
            let message = format!("declared and not used: {}", name.text);
            return name.position.semantic(message);
        }
        self.frame.targets.pop();
        self.frame.scopes.pop();
        cases.append(&mut default);
        statements.push(hir::Statement::Switch(hir::Switch {
            id,
            value: constant(Constant::I32(0)),
            cases: vec![hir::Case {
                labels: Vec::new(),
                is_default: true,
                body: cases,
            }],
        }));
        output.push(hir::Statement::Block(statements));
        Ok(())
    }

    // Code that depends on all types in interfaces

    /// Returns the function that calls a method of an interface.
    pub(crate) fn method_helper(&mut self, method: &Method) -> usize {
        let known = self
            .dynamic_methods
            .iter()
            .position(|known| known == method);
        let index = known.unwrap_or_else(|| {
            self.dynamic_methods.push(method.clone());
            self.dynamic_methods.len() - 1
        });
        let function = self.helper(Helper::Method(index)).0;
        let any = self.types.any();
        self.receivers.insert(function, any);
        self.functions[function] = method.signature.clone();
        function
    }

    /// Runs different code for each type that an interface can hold. The reference must not be
    /// null.
    pub(crate) fn for_each_type(
        &mut self,
        value: &hir::Expression,
        output: &mut Vec<hir::Statement>,
        mut code: impl FnMut(&mut Self, GoType, HeapTypeId, &mut Vec<hir::Statement>) -> bool,
    ) {
        let kind = self.keep(type_of(value.clone()), output);
        for (ty, object) in self.types.dynamic_types() {
            let mut body = Vec::new();
            if !code(self, ty, object, &mut body) {
                continue;
            }
            output.push(hir::Statement::If {
                condition: compare(IntPredicate::Eq, kind.clone(), type_index(object)),
                then_body: body,
                else_body: Vec::new(),
            });
        }
    }

    pub(crate) fn dispatch_method(
        &mut self,
        index: usize,
    ) -> (usize, Option<Type>, Vec<hir::Statement>) {
        let method = self.dynamic_methods[index].clone();
        let any = Type::Ref(self.types.any_object());
        let object = local(self.temporary(any), any);
        let mut arguments = Vec::new();
        for &parameter in &method.signature.parameters {
            for ty in self.types.parts(parameter) {
                arguments.push(local(self.temporary(ty), ty));
            }
        }
        let count = self.frame.locals.len();
        let result = method.signature.results.first();
        let result = result.map(|&result| self.types.parts(result)[0]);
        let mut output = Vec::new();
        self.check_pointer(Position::LIBRARY, &object, &mut output);
        self.for_each_type(&object.clone(), &mut output, |checker, ty, _, body| {
            let Some(selection) = checker.method_of(ty, &method) else {
                return false;
            };
            let value = checker.held_value(&object, ty, body);
            let base = Located::Value(value);
            let Ok((function, mut parts)) =
                checker.method_call(Position::LIBRARY, base, &selection, body)
            else {
                return false;
            };
            parts.extend(arguments.iter().cloned());
            let call = hir::Expression {
                ty: result,
                kind: ExpressionKind::Call(FunctionIndex(function), parts),
                location: None,
            };
            if result.is_some() {
                body.push(hir::Statement::Return(Some(call)));
            } else {
                body.push(hir::Statement::Expression(call));
                body.push(hir::Statement::Return(None));
            }
            true
        });
        output.push(hir::Statement::Unreachable);
        (count, result, output)
    }

    /// The code that decides whether a value has the methods of an interface.
    pub(crate) fn implements(&mut self, interface: GoType) -> Vec<hir::Statement> {
        let any = Type::Ref(self.types.any_object());
        let object = local(self.temporary(any), any);
        let answer = |value| hir::Statement::Return(Some(constant(Constant::Bool(value))));
        let mut output = vec![hir::Statement::If {
            condition: compare(IntPredicate::Eq, object.clone(), null(any)),
            then_body: vec![answer(false)],
            else_body: Vec::new(),
        }];
        self.for_each_type(&object, &mut output, |checker, ty, _, body| {
            body.push(answer(true));
            checker.missing_method(ty, interface).is_none()
        });
        output.push(answer(false));
        output
    }

    /// The code that names the first method that a value lacks.
    pub(crate) fn missing(&mut self, interface: GoType) -> Vec<hir::Statement> {
        let any = Type::Ref(self.types.any_object());
        let object = local(self.temporary(any), any);
        let mut found = Vec::new();
        self.for_each_type(&object, &mut found, |checker, ty, _, body| {
            let Some(missing) = checker.missing_method(ty, interface) else {
                return false;
            };
            let text = checker.text(&missing);
            checker.return_parts(text, body);
            true
        });
        let mut output = vec![hir::Statement::If {
            condition: compare(IntPredicate::Ne, object, null(any)),
            then_body: found,
            else_body: Vec::new(),
        }];
        let text = self.text("");
        self.return_parts(text, &mut output);
        output
    }

    /// The code that names the type of a value, or tells whether it is a string.
    pub(crate) fn describe_type(&mut self, is_text: bool) -> Vec<hir::Statement> {
        let any = Type::Ref(self.types.any_object());
        let object = local(self.temporary(any), any);
        let mut output = Vec::new();
        self.for_each_type(&object, &mut output, |checker, ty, _, body| {
            if is_text {
                let answer = checker.types.underlying(ty) == GoType::String;
                body.push(hir::Statement::Return(Some(constant(Constant::Bool(
                    answer,
                )))));
            } else {
                let name = checker.types.full_name(ty);
                let text = checker.text(&name);
                checker.return_parts(text, body);
            }
            true
        });
        output.push(hir::Statement::Unreachable);
        output
    }

    /// The code that compares values in interfaces.
    pub(crate) fn compare_interfaces(&mut self) -> Vec<hir::Statement> {
        let any = Type::Ref(self.types.any_object());
        let [lhs, rhs] = [0, 1].map(|_| local(self.temporary(any), any));
        let answer = |value| hir::Statement::Return(Some(value));
        let is_nil = |value: &hir::Expression| compare(IntPredicate::Eq, value.clone(), null(any));
        let either = ExpressionKind::Or(Box::new(is_nil(&lhs)), Box::new(is_nil(&rhs)));
        let mut output = vec![hir::Statement::If {
            condition: make(Type::Bool, either),
            then_body: vec![answer(compare(IntPredicate::Eq, lhs.clone(), rhs.clone()))],
            else_body: Vec::new(),
        }];
        output.push(hir::Statement::If {
            condition: compare(IntPredicate::Ne, type_of(lhs.clone()), type_of(rhs.clone())),
            then_body: vec![answer(constant(Constant::Bool(false)))],
            else_body: Vec::new(),
        });
        self.for_each_type(&lhs.clone(), &mut output, |checker, ty, _, body| {
            if !checker.types.is_comparable(ty) {
                let name = checker.types.full_name(ty);
                let text = checker.text(&name);
                if let Ok(function) = checker.library_function("panicUncomparable") {
                    let call = checker.invoke(Position::LIBRARY, function, text);
                    body.push(hir::Statement::Expression(call));
                }
                body.push(hir::Statement::Unreachable);
                return true;
            }
            let values = [&lhs, &rhs].map(|value| checker.held_value(value, ty, body));
            let [lhs, rhs] = values;
            let equal = checker.typed_binary(BinaryOp::Equal, ty, lhs, rhs);
            body.push(answer(value_of(equal)));
            true
        });
        output.push(hir::Statement::Unreachable);
        output
    }

    /// Checks a call of a method that a selection found. Returns the function and the parts of
    /// the receiver.
    pub(crate) fn method_call(
        &mut self,
        position: Position,
        base: Located,
        selection: &Selection,
        output: &mut Vec<hir::Statement>,
    ) -> Result<(usize, Vec<hir::Expression>)> {
        match selection.found {
            Found::Method(method) => {
                let receiver = self.receiver(position, base, selection, method, output)?;
                Ok((method, receiver))
            }
            Found::Dynamic(method) => {
                let holder = self.follow(position, base, &selection.path, output)?;
                let value = self.located_value(holder, output);
                let methods = self.types.method_set(value.ty).unwrap_or_default();
                let method = methods[method].clone();
                let function = self.method_helper(&method);
                Ok((function, self.parts_of(value)))
            }
            Found::Field => position.semantic("this is not a method"),
        }
    }

    /// Creates a call for its effects only.
    pub(crate) fn call_library(
        &mut self,
        position: Position,
        name: &str,
        arguments: Vec<hir::Expression>,
    ) -> Result<hir::Statement> {
        let function = self.library_function(name)?;
        let mut call = self.invoke(position, function, arguments);
        call.location = Some(location(position));
        Ok(hir::Statement::Expression(call))
    }
}
