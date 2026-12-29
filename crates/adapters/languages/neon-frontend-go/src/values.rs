//! Checks expressions and turns them into HIR.
//!
//! Constants are computed exactly. A shift like `1 << n` has no type until something around
//! it decides on one, so it stays a tree of its own until then.

use neon_hir as hir;
use neon_hir::{ExpressionKind, FunctionIndex};
use neon_nir::{BinaryOp as Nir, Constant, FloatPredicate, IntPredicate, Type};

use crate::ast::{self, BinaryOp, Literal, UnaryOp};
use crate::check::{Checker, Entity, Reference, Result, location};
use crate::error::Position;
use crate::lists::{compare, null, with_statements};
use crate::number::{BitOp, Number};
use crate::places::{Located, object_operand};
use crate::types::{Field, GoType, Signature, Unrepresentable, Value};

/// The most bits of an integer constant without a type, as in Go's own compiler.
const MAXIMUM_BITS: usize = 512;

/// The most that a constant can be shifted by, as in Go's own compiler.
const MAXIMUM_SHIFT: i64 = 1074;

/// The longest constant string, in bytes.
const MAXIMUM_TEXT: usize = 1 << 24;

/// A checked expression.
#[derive(Debug, Clone)]
pub(crate) struct Operand {
    pub(crate) position: Position,
    pub(crate) ty: GoType,
    pub(crate) kind: OperandKind,
    /// Whether it is a variable or an element of one, so that slices can refer to it.
    pub(crate) is_addressable: bool,
}

#[derive(Debug, Clone)]
pub(crate) enum OperandKind {
    Constant(Value),
    /// A value of a scalar type.
    Value(hir::Expression),
    /// The parts of a value of another type. `nil` without a type has none.
    Parts(Vec<hir::Expression>),
    /// A structure, by the reference to its object.
    Object(hir::Expression),
    /// A value of an untyped type.
    Untyped(Untyped),
}

/// Operations that are not constant and have no type yet.
#[derive(Debug, Clone)]
pub(crate) enum Untyped {
    Constant(Position, Number),
    /// An operation whose second operand decides nothing about the type: its value and type.
    Shift(Position, BinaryOp, Box<Self>, Box<hir::Expression>, GoType),
    Unary(Position, UnaryOp, Box<Self>),
    Binary(Position, BinaryOp, Box<Self>, Box<Self>),
}

impl Operand {
    fn new(position: Position, ty: GoType, kind: OperandKind) -> Self {
        Self {
            position,
            ty,
            kind,
            is_addressable: false,
        }
    }

    pub(crate) fn constant(position: Position, ty: GoType, value: Value) -> Self {
        Self::new(position, ty, OperandKind::Constant(value))
    }

    pub(crate) fn is_constant(&self) -> bool {
        matches!(self.kind, OperandKind::Constant(_))
    }

    pub(crate) fn value(position: Position, ty: GoType, value: hir::Expression) -> Self {
        Self::new(position, ty, OperandKind::Value(value))
    }

    pub(crate) fn into_constant(self) -> Option<(GoType, Value)> {
        match self.kind {
            OperandKind::Constant(value) => Some((self.ty, value)),
            _ => None,
        }
    }

    fn number(&self) -> Option<&Number> {
        match &self.kind {
            OperandKind::Constant(Value::Number(number)) => Some(number),
            _ => None,
        }
    }

    /// Returns the tree of a numeric operand with an untyped type.
    fn into_untyped(self) -> Option<Untyped> {
        match self.kind {
            OperandKind::Constant(Value::Number(number)) => {
                Some(Untyped::Constant(self.position, number))
            }
            OperandKind::Untyped(tree) => Some(tree),
            _ => None,
        }
    }
}

/// Returns the code for an operand of a scalar type that is not untyped.
pub(crate) fn value_of(operand: Operand) -> hir::Expression {
    let constant = match operand.kind {
        OperandKind::Value(value) => return value,
        OperandKind::Constant(Value::Bool(value)) => Constant::Bool(value),
        OperandKind::Constant(Value::Number(number)) => operand.ty.constant(&number),
        // The callers have excluded these.
        OperandKind::Constant(Value::Text(_))
        | OperandKind::Untyped(_)
        | OperandKind::Parts(_)
        | OperandKind::Object(_) => Constant::Bool(false),
    };
    expression(
        operand.position,
        constant.ty(),
        ExpressionKind::Constant(constant),
    )
}

fn expression(position: Position, ty: Type, kind: ExpressionKind) -> hir::Expression {
    hir::Expression {
        ty: Some(ty),
        kind,
        location: Some(location(position)),
    }
}

/// Reports a number that a type cannot represent.
fn represent(position: Position, ty: GoType, number: &Number) -> Result<Number> {
    ty.represent(number).or_else(|reason| match reason {
        Unrepresentable::Overflow => position.semantic(format!("constant {number} overflows {ty}")),
        Unrepresentable::Truncated => {
            position.semantic(format!("constant {number} truncated to {ty}"))
        }
    })
}

/// Converts an operand with an untyped type to a numeric type.
pub(crate) fn convert(
    checker: &mut Checker<'_>,
    operand: Operand,
    ty: GoType,
    context: &str,
) -> Result<Operand> {
    let position = operand.position;
    if operand.ty == GoType::Nil && checker.types.has_nil(ty) {
        let parts = checker.zero(ty);
        return Ok(Operand::new(position, ty, OperandKind::Parts(parts)));
    }
    if !operand.ty.is_untyped() || !ty.is_numeric() {
        let from = checker.types.name(operand.ty);
        let ty = checker.types.name(ty);
        return position.semantic(format!(
            "cannot use a value of type {from} as {ty} in {context}"
        ));
    }
    if let Some(number) = operand.number() {
        let number = represent(position, ty, number)?;
        return Ok(Operand::constant(position, ty, Value::Number(number)));
    }
    match operand.kind {
        OperandKind::Untyped(tree) => {
            let value = checker.typed(tree, ty)?;
            Ok(Operand::value(position, ty, value))
        }
        _ => Ok(operand),
    }
}

impl Checker<'_> {
    /// Converts a value implicitly, as for an assignment.
    pub(crate) fn assignable(
        &mut self,
        operand: Operand,
        ty: GoType,
        context: &str,
    ) -> Result<Operand> {
        let from = operand.ty;
        let is_free = matches!(from, GoType::UntypedBool | GoType::UntypedString);
        let is_same = from == ty
            || is_free && from.basic() == ty.basic()
            || !(from.has_name() && ty.has_name())
                && self.types.underlying(from) == self.types.underlying(ty);
        if is_same {
            return Ok(Operand { ty, ..operand });
        }
        if self.types.methods(ty).is_some() {
            return self.interface_value(operand, ty, context);
        }
        let is_constant = from != from.default() || from == GoType::Nil;
        if matches!(ty, GoType::Parameter(_)) && is_constant && self.open_constant(&operand, ty) {
            return Ok(self.open_result(operand.position, ty));
        }
        convert(self, operand, ty, context)
    }

    pub(crate) fn expression(&mut self, source: &ast::Expression) -> Result<Operand> {
        self.nested(source.position, |checker| checker.expression_kind(source))
    }

    fn expression_kind(&mut self, source: &ast::Expression) -> Result<Operand> {
        let position = source.position;
        match &source.kind {
            ast::ExpressionKind::Group(inner) => self.expression(inner),
            ast::ExpressionKind::Literal(literal) => {
                let (ty, value) = match literal {
                    Literal::Integer(number) => {
                        if number.bits() > MAXIMUM_BITS {
                            return position.semantic("integer constant overflow");
                        }
                        (GoType::UntypedInt, Value::Number(number.clone()))
                    }
                    Literal::Float(number) => (GoType::UntypedFloat, Value::Number(number.clone())),
                    Literal::Rune(character) => {
                        let number = i64::from(u32::from(*character)).into();
                        (GoType::UntypedRune, Value::Number(number))
                    }
                    Literal::Text(text) => (GoType::UntypedString, Value::Text(text.clone())),
                };
                Ok(Operand::constant(position, ty, value))
            }
            ast::ExpressionKind::Name(name) => self.name(position, name),
            ast::ExpressionKind::Unary(op, operand) => {
                let operand = self.expression(operand)?;
                self.unary(position, *op, operand)
            }
            ast::ExpressionKind::Binary(op, lhs, rhs) => {
                let lhs = self.expression(lhs)?;
                let rhs = self.expression(rhs)?;
                self.binary(position, *op, lhs, rhs)
            }
            ast::ExpressionKind::Call(callee, arguments, is_spread) => {
                self.call_value(position, callee, arguments, *is_spread)
            }
            ast::ExpressionKind::Index(list, index) => match self.generic_function(source)? {
                Some(generic) => self.generic_value(position, generic),
                None => self.index_expression(position, list, index),
            },
            ast::ExpressionKind::Instance(..) => match self.generic_function(source)? {
                Some(generic) => self.generic_value(position, generic),
                None => position.semantic("more than one index"),
            },
            ast::ExpressionKind::Slice(list, bounds) => {
                self.slice_expression(position, list, bounds)
            }
            ast::ExpressionKind::Composite(ty, elements) => self.composite(position, ty, elements),
            ast::ExpressionKind::Type(_) => position.semantic("a type is not an expression"),
            ast::ExpressionKind::Select(base, name) => match self.format_function(source)? {
                Some(name) => {
                    let function = self.package_function(position, &name)?;
                    Ok(self.function_value(position, function))
                }
                None => self.select_expression(position, base, name),
            },
            ast::ExpressionKind::Address(target) => self.address_expression(position, target),
            ast::ExpressionKind::Dereference(pointer) => {
                let pointer = self.expression(pointer)?;
                let mut output = Vec::new();
                let place = self.pointee(position, pointer, &mut output)?;
                let value = self.load(&place, &mut output);
                let value = Operand { position, ..value };
                Ok(self.with_effects(output, value))
            }
            ast::ExpressionKind::Function(function) => self.literal(function),
            ast::ExpressionKind::Assert(value, Some(ty)) => {
                match self.assertion(position, value, ty, false)?.pop() {
                    Some(value) => Ok(value),
                    None => position.semantic("invalid type assertion"),
                }
            }
            ast::ExpressionKind::Assert(_, None) => {
                position.semantic("use of .(type) outside type switch")
            }
        }
    }

    fn name(&mut self, position: Position, name: &str) -> Result<Operand> {
        match self.lookup(name) {
            Some(Entity::Constant(ty, value)) => Ok(Operand::constant(position, ty, value)),
            Some(Entity::PackageConstant(index)) => {
                let (ty, value) = self.package_constant(index, position)?;
                Ok(Operand::constant(position, ty, value))
            }
            Some(Entity::Iota) => match self.iota {
                Some(iota) => {
                    let value = Value::Number((iota as i64).into());
                    Ok(Operand::constant(position, GoType::UntypedInt, value))
                }
                None => position.semantic("cannot use iota outside constant declaration"),
            },
            Some(Entity::Variable(local, ty)) => {
                self.mark_used(local);
                let parts = self.local_parts(local, ty);
                Ok(self.variable(position, ty, parts))
            }
            Some(Entity::Boxed(local, ty)) => {
                self.mark_used(local);
                let place = self.boxed_place(local, ty);
                let mut output = Vec::new();
                let value = self.load(&place, &mut output);
                let value = Operand { position, ..value };
                Ok(self.with_effects(output, value))
            }
            Some(Entity::PackageVariable(index)) => {
                let (ty, global) = self.used_package_variable(index, position)?;
                if self.types.fields(ty).is_some() {
                    let object = self.types.pointer_type(ty);
                    let object = expression(position, object, ExpressionKind::Global(global));
                    return Ok(Operand {
                        position,
                        ..object_operand(ty, object)
                    });
                }
                let parts = self.global_parts(global, ty);
                Ok(self.variable(position, ty, parts))
            }
            Some(Entity::Nil) => Ok(Operand::new(
                position,
                GoType::Nil,
                OperandKind::Parts(Vec::new()),
            )),
            Some(Entity::GenericFunction(generic)) => {
                self.generic_value(position, (generic, Vec::new()))
            }
            Some(Entity::Type(_) | Entity::PackageType(_) | Entity::GenericType(_)) => {
                position.semantic(format!("{name} is not an expression"))
            }
            Some(Entity::Function(index)) => Ok(self.function_value(position, index)),
            Some(Entity::Package(..)) => {
                position.semantic(format!("use of package {name} without selector"))
            }
            Some(Entity::Builtin(_)) => {
                position.semantic(format!("{name} (built-in) must be called"))
            }
            None => self.unknown(name, position),
        }
    }

    fn variable(&self, position: Position, ty: GoType, parts: Vec<hir::Expression>) -> Operand {
        Operand {
            position,
            is_addressable: true,
            ..self.operand(ty, parts)
        }
    }

    /// Evaluates statements before a value.
    pub(crate) fn with_effects(
        &mut self,
        statements: Vec<hir::Statement>,
        mut operand: Operand,
    ) -> Operand {
        if statements.is_empty() {
            return operand;
        }
        operand.kind = match operand.kind {
            OperandKind::Value(value) => OperandKind::Value(with_statements(statements, value)),
            OperandKind::Object(value) => OperandKind::Object(with_statements(statements, value)),
            OperandKind::Parts(parts) => OperandKind::Parts(Self::bundle(statements, parts)),
            // Constants have no effects.
            kind => kind,
        };
        operand
    }

    /// Checks `&target`.
    fn address_expression(
        &mut self,
        position: Position,
        target: &ast::Expression,
    ) -> Result<Operand> {
        let mut literal = target;
        while let ast::ExpressionKind::Group(inner) = &literal.kind {
            literal = inner;
        }
        if let ast::ExpressionKind::Composite(..) = &literal.kind {
            let value = self.expression(literal)?;
            return Ok(self.new_pointer(position, value));
        }
        let mut output = Vec::new();
        match self.located(literal, &mut output)? {
            Located::Place(place) => {
                let ty = self.place_type(&place).unwrap_or(GoType::Nil);
                let pointer = self.address(&place, &mut output);
                let parts = Self::bundle(output, vec![pointer]);
                let ty = self.types.pointer(ty);
                Ok(self.operand_at(position, ty, parts))
            }
            Located::Value(value) => {
                let ty = self.types.name(value.ty);
                position.semantic(format!("cannot take address of a value of type {ty}"))
            }
        }
    }

    /// Returns a variable of the package, and remembers that something refers to it.
    pub(crate) fn used_package_variable(
        &mut self,
        index: usize,
        position: Position,
    ) -> Result<(GoType, hir::GlobalIndex)> {
        self.references.insert(Reference::Variable(index));
        self.package_variable(index, position)
    }

    // Calls

    /// Returns the name in the library of a function of an imported package, if the expression
    /// is one.
    pub(crate) fn format_function(&mut self, callee: &ast::Expression) -> Result<Option<String>> {
        match &callee.kind {
            ast::ExpressionKind::Group(inner) => self.format_function(inner),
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
        let start = if name.starts_with("fmt") {
            3
        } else {
            "errors".len()
        };
        let (package, name) = name.split_at(start);
        position.unsupported(format!("`{package}.{name}`"))
    }

    /// Checks the values for a number of variables. A type assertion also tells whether it
    /// succeeded if there are two.
    pub(crate) fn operands_for(
        &mut self,
        count: usize,
        sources: &[ast::Expression],
    ) -> Result<Vec<Operand>> {
        if let ([source], 2) = (sources, count) {
            let mut value = source;
            while let ast::ExpressionKind::Group(inner) = &value.kind {
                value = inner;
            }
            if let ast::ExpressionKind::Assert(value, Some(ty)) = &value.kind {
                return self.assertion(source.position, value, ty, true);
            }
            if let ast::ExpressionKind::Index(map, key) = &value.kind
                && self.as_type(value)?.is_none()
                && self.generic_function(value)?.is_none()
            {
                let map = self.expression(map)?;
                if self.types.entry(map.ty).is_some() {
                    return self.map_index(source.position, map, key);
                }
            }
        }
        self.operands(sources)
    }

    /// Checks several values. A call that returns several can stand for all of them.
    pub(crate) fn operands(&mut self, sources: &[ast::Expression]) -> Result<Vec<Operand>> {
        if let [source] = sources {
            let mut call = source;
            while let ast::ExpressionKind::Group(inner) = &call.kind {
                call = inner;
            }
            if let ast::ExpressionKind::Call(callee, arguments, is_spread) = &call.kind {
                let position = source.position;
                let call = self.nested(position, |checker| {
                    checker.function_call(position, callee, arguments, *is_spread)
                })?;
                if let Some((types, call)) = call {
                    let results = self.results(position, &types, call);
                    if results.is_empty() {
                        return position.semantic("a call without a value is used as value");
                    }
                    return Ok(results);
                }
            }
        }
        sources
            .iter()
            .map(|source| self.expression(source))
            .collect()
    }

    /// Checks the arguments of a call and returns all of their parts.
    pub(crate) fn arguments(
        &mut self,
        position: Position,
        signature: &Signature,
        arguments: &[ast::Expression],
        is_spread: bool,
    ) -> Result<Vec<hir::Expression>> {
        let arguments = if arguments.is_empty() {
            Vec::new()
        } else {
            self.operands(arguments)?
        };
        self.arguments_of(position, signature, arguments, is_spread)
    }

    /// The same for arguments that were checked already.
    pub(crate) fn arguments_of(
        &mut self,
        position: Position,
        signature: &Signature,
        mut arguments: Vec<Operand>,
        is_spread: bool,
    ) -> Result<Vec<hir::Expression>> {
        let mut types = signature.parameters.clone();
        let count = types.len();
        if is_spread && !signature.is_variadic {
            return position.semantic("have (...) but the function is not variadic");
        }
        let mut rest = None;
        if signature.is_variadic
            && !is_spread
            && arguments.len() + 1 >= count
            && let Some(ty) = types.pop()
        {
            rest = Some((ty, arguments.split_off(count - 1)));
        }
        if arguments.len() != types.len() {
            let what = if arguments.len() < types.len() {
                "not enough"
            } else {
                "too many"
            };
            return position.semantic(format!("{what} arguments in call"));
        }
        let mut parts = Vec::new();
        for (argument, ty) in arguments.into_iter().zip(types) {
            let argument = self.assignable(argument, ty, "argument")?;
            parts.extend(self.by_value(argument));
        }
        if let Some((ty, values)) = rest {
            // Without any, the slice is nil.
            if values.is_empty() {
                parts.extend(self.zero(ty));
            } else {
                let element = self.types.element(ty).unwrap_or(ty);
                let length = values.len() as i64;
                let values = values.into_iter().zip(0..).map(|(value, index)| {
                    let value = self.assignable(value, element, "argument")?;
                    Ok((index, value))
                });
                let values = values.collect::<Result<_>>()?;
                parts.extend(self.new_list(ty, element, length, values));
            }
        }
        Ok(parts)
    }

    /// Creates a call with the parts of all arguments. Its value is the first part of the first
    /// result.
    pub(crate) fn invoke(
        &mut self,
        position: Position,
        index: usize,
        arguments: Vec<hir::Expression>,
    ) -> hir::Expression {
        let result = self.functions[index].results.first().copied();
        hir::Expression {
            ty: result.map(|result| self.types.parts(result)[0]),
            kind: ExpressionKind::Call(FunctionIndex(index), arguments),
            location: Some(location(position)),
        }
    }

    /// Returns the results of a call. The called function has left all parts but the first in
    /// global variables.
    pub(crate) fn results(
        &mut self,
        position: Position,
        types: &[GoType],
        call: hir::Expression,
    ) -> Vec<Operand> {
        let mut statements = Vec::new();
        let mut call = Some(call);
        let mut count = 0;
        let mut results = Vec::new();
        for &ty in types {
            let mut parts = Vec::new();
            for ty in self.types.parts(ty) {
                let part = call.take().unwrap_or_else(|| {
                    let global = self.result_global(count, ty);
                    expression(position, ty, ExpressionKind::Global(global))
                });
                parts.push(self.keep(part, &mut statements));
                count += 1;
            }
            results.push(Operand {
                position,
                ..self.operand(ty, parts)
            });
        }
        // The first part evaluates all others.
        if let Some(first) = results.first_mut() {
            let bundled = |value: &mut hir::Expression, statements| {
                *value = with_statements(statements, value.clone());
            };
            match &mut first.kind {
                OperandKind::Value(value) => bundled(value, statements),
                OperandKind::Parts(parts) => {
                    if let Some(first) = parts.first_mut() {
                        bundled(first, statements);
                    }
                }
                _ => {}
            }
        }
        results
    }

    fn call_value(
        &mut self,
        position: Position,
        callee: &ast::Expression,
        arguments: &[ast::Expression],
        is_spread: bool,
    ) -> Result<Operand> {
        if let Some((types, call)) = self.function_call(position, callee, arguments, is_spread)? {
            let mut results = self.results(position, &types, call);
            return match (results.pop(), results.is_empty()) {
                (Some(result), true) => Ok(result),
                (Some(_), false) => {
                    position.semantic("a call with several results is used as a single value")
                }
                (None, _) => position.semantic("a call without a value is used as value"),
            };
        }
        let mut function = callee;
        while let ast::ExpressionKind::Group(inner) = &function.kind {
            function = inner;
        }
        if let ast::ExpressionKind::Name(name) = &function.kind
            && let Some(Entity::Builtin(builtin)) = self.lookup(name)
        {
            return self.builtin(position, builtin, arguments, is_spread);
        }
        let Some(ty) = self.as_type(function)? else {
            return position.semantic("cannot call this expression");
        };
        let ([argument], false) = (arguments, is_spread) else {
            return position.semantic("a conversion needs exactly one argument");
        };
        let argument = self.expression(argument)?;
        self.conversion(position, argument, ty)
    }

    /// Converts a value to a type explicitly.
    fn conversion(&mut self, position: Position, operand: Operand, ty: GoType) -> Result<Operand> {
        let from = operand.ty;
        if from == ty {
            // The result does not belong to a variable any more.
            let kind = match operand.kind {
                OperandKind::Parts(_) | OperandKind::Object(_) => {
                    OperandKind::Parts(self.by_value(operand))
                }
                kind => kind,
            };
            return Ok(Operand::new(position, ty, kind));
        }
        if self.types.methods(ty).is_some() {
            return self.interface_value(operand, ty, "conversion");
        }
        let is_open = |ty| matches!(ty, GoType::Parameter(_));
        if is_open(from) || is_open(ty) {
            if self.open_conversion(&operand, ty) {
                return Ok(self.open_result(position, ty));
            }
            let (from, ty) = (self.types.name(from), self.types.name(ty));
            let message = format!("cannot convert a value of type {from} to {ty}");
            return position.semantic(message);
        }
        if self.have_same_values(from, ty) {
            // Only the type changes.
            let kind = match operand.kind {
                OperandKind::Parts(_) | OperandKind::Object(_) => {
                    OperandKind::Parts(self.by_value(operand))
                }
                kind => kind,
            };
            return Ok(Operand::new(position, ty, kind));
        }
        if !from.is_scalar() || !ty.is_scalar() {
            let name = self.types.name(from);
            return match self.list_conversion(position, operand, ty)? {
                Some(value) => Ok(value),
                None => {
                    let ty = self.types.name(ty);
                    position.semantic(format!("cannot convert a value of type {name} to {ty}"))
                }
            };
        }
        if !from.is_numeric() || !ty.is_numeric() {
            return position.semantic(format!("cannot convert a value of type {from} to {ty}"));
        }
        if let Some(number) = operand.number() {
            let number = represent(position, ty, number)?;
            return Ok(Operand::constant(position, ty, Value::Number(number)));
        }
        let OperandKind::Value(value) = operand.kind else {
            return convert(self, operand, ty, "conversion");
        };
        Ok(Operand::value(position, ty, cast(value, from, ty)))
    }

    /// Whether a conversion between two types changes nothing about the value.
    pub(crate) fn have_same_values(&self, from: GoType, to: GoType) -> bool {
        let same = |from, to| {
            let (from, to) = (self.types.underlying(from), self.types.underlying(to));
            let is_same = |fields: (&Field, &Field)| {
                let (from, to) = fields;
                (&from.name, from.ty, from.is_embedded) == (&to.name, to.ty, to.is_embedded)
            };
            from == to
                || match (self.types.fields(from), self.types.fields(to)) {
                    // Only tags may differ.
                    (Some(from), Some(to)) => {
                        from.len() == to.len() && from.iter().zip(to).all(is_same)
                    }
                    _ => false,
                }
        };
        // Objects for structures with other tags have another type.
        let has_same_target = || match (from, to) {
            (GoType::Pointer(_), GoType::Pointer(_)) => {
                let target = |ty| self.types.target(ty).map(|ty| self.types.underlying(ty));
                target(from) == target(to)
            }
            _ => false,
        };
        from != GoType::Nil && (same(from, to) || has_same_target())
    }

    // Operators

    fn unary(&mut self, position: Position, op: UnaryOp, operand: Operand) -> Result<Operand> {
        let ty = operand.ty;
        if let GoType::Parameter(_) = ty {
            let is_defined = match op {
                UnaryOp::Not => self.types.all(ty, |ty| ty.basic() == GoType::Bool),
                UnaryOp::Complement => self.types.all(ty, GoType::is_integer),
                _ => self.types.all(ty, GoType::is_numeric),
            };
            if is_defined {
                return Ok(self.open_result(position, ty));
            }
        }
        let is_defined = match op {
            UnaryOp::Plus | UnaryOp::Negate => ty.is_numeric(),
            UnaryOp::Not => ty.basic() == GoType::Bool,
            UnaryOp::Complement => ty.is_integer(),
        };
        if !is_defined {
            let symbol = match op {
                UnaryOp::Plus => "+",
                UnaryOp::Negate => "-",
                UnaryOp::Not => "!",
                UnaryOp::Complement => "^",
            };
            let ty = self.types.name(ty);
            let message = format!("operator {symbol} not defined on a value of type {ty}");
            return position.semantic(message);
        }
        match operand.kind {
            OperandKind::Constant(Value::Bool(value)) => {
                Ok(Operand::constant(position, ty, Value::Bool(!value)))
            }
            OperandKind::Constant(Value::Number(number)) => {
                let number = match op {
                    UnaryOp::Negate => number.negate(),
                    UnaryOp::Complement => {
                        // For unsigned types, this only affects the bits that they have.
                        let mask = if ty.is_unsigned() {
                            let low = Number::from(-1).shift_left(ty.bits() as usize);
                            low.combine(BitOp::Xor, &(-1).into())
                        } else {
                            (-1).into()
                        };
                        number.combine(BitOp::Xor, &mask)
                    }
                    _ => number,
                };
                number_constant(position, ty, Some(number), "operation")
            }
            OperandKind::Untyped(tree) => Ok(Operand {
                position,
                ty,
                kind: OperandKind::Untyped(Untyped::Unary(position, op, Box::new(tree))),
                is_addressable: false,
            }),
            OperandKind::Value(value) => {
                let value = unary_value(position, op, ty, value);
                Ok(Operand::value(position, ty, value))
            }
            // No operator is defined on strings.
            OperandKind::Constant(Value::Text(_))
            | OperandKind::Parts(_)
            | OperandKind::Object(_) => Ok(operand),
        }
    }

    pub(crate) fn binary(
        &mut self,
        position: Position,
        op: BinaryOp,
        mut lhs: Operand,
        mut rhs: Operand,
    ) -> Result<Operand> {
        if matches!(op, BinaryOp::ShiftLeft | BinaryOp::ShiftRight) {
            return self.shift(position, op, lhs, rhs);
        }
        if let Some(result) = self.open_binary(position, op, &lhs, &rhs)? {
            return Ok(result);
        }
        let symbol = op.symbol();
        match (lhs.ty.is_untyped(), rhs.ty.is_untyped()) {
            (true, true) => {
                let ty = lhs.ty.wider(rhs.ty);
                (lhs.ty, rhs.ty) = (ty, ty);
            }
            (true, false) if rhs.ty.is_numeric() => {
                lhs = convert(self, lhs, rhs.ty, "operation")?;
            }
            (false, true) if lhs.ty.is_numeric() => {
                rhs = convert(self, rhs, lhs.ty, "operation")?;
            }
            _ => {}
        }
        // Other constants and comparisons take the type of the other operand as well.
        let is_free = |ty| matches!(ty, GoType::UntypedBool | GoType::UntypedString);
        if lhs.ty.basic() == rhs.ty.basic() {
            if is_free(lhs.ty) {
                lhs.ty = rhs.ty;
            } else if is_free(rhs.ty) {
                rhs.ty = lhs.ty;
            }
        }
        let is_nil = [lhs.ty, rhs.ty].map(|ty| ty == GoType::Nil);
        if (is_nil[0] && self.types.has_nil(rhs.ty) || is_nil[1] && self.types.has_nil(lhs.ty))
            && matches!(op, BinaryOp::Equal | BinaryOp::NotEqual)
        {
            let list = if lhs.ty == GoType::Nil { rhs } else { lhs };
            let array = self.parts_of(list).swap_remove(0);
            let predicate = if op == BinaryOp::Equal {
                IntPredicate::Eq
            } else {
                IntPredicate::Ne
            };
            let null = null(array.ty.unwrap_or(Type::Ptr));
            let value = compare(predicate, array, null);
            return Ok(Operand::value(position, GoType::UntypedBool, value));
        }
        let have_methods = [lhs.ty, rhs.ty].map(|ty| self.types.methods(ty).is_some());
        if op.is_comparison() && lhs.ty != rhs.ty && (have_methods[0] || have_methods[1]) {
            for operand in [&lhs, &rhs] {
                if !self.types.is_comparable(operand.ty) {
                    let ty = self.types.name(operand.ty);
                    let message = format!("operator {symbol} not defined on values of type {ty}");
                    return position.semantic(message);
                }
            }
            if have_methods[0] && self.missing_method(rhs.ty.default(), lhs.ty).is_none() {
                rhs = self.interface_value(rhs, lhs.ty, "comparison")?;
            } else if have_methods[1] && self.missing_method(lhs.ty.default(), rhs.ty).is_none() {
                lhs = self.interface_value(lhs, rhs.ty, "comparison")?;
            }
        }
        // Values can be compared if one could be assigned to the other.
        if op.is_comparison()
            && lhs.ty != rhs.ty
            && !(lhs.ty.has_name() && rhs.ty.has_name())
            && self.types.underlying(lhs.ty) == self.types.underlying(rhs.ty)
        {
            rhs.ty = lhs.ty;
        }
        let ty = lhs.ty;
        if ty != rhs.ty {
            let (ty, other) = (self.types.name(ty), self.types.name(rhs.ty));
            let message = format!("mismatched types {ty} and {other} for {symbol}");
            return position.semantic(message);
        }
        let is_defined = match op {
            BinaryOp::Equal | BinaryOp::NotEqual => self.types.is_comparable(ty),
            BinaryOp::And | BinaryOp::Or => ty.basic() == GoType::Bool,
            BinaryOp::Add => ty.is_numeric() || ty.basic() == GoType::String,
            BinaryOp::Subtract | BinaryOp::Multiply | BinaryOp::Divide => ty.is_numeric(),
            _ if op.is_comparison() => ty.is_numeric() || ty.basic() == GoType::String,
            _ => ty.is_integer(),
        };
        if !is_defined {
            let ty = self.types.name(ty);
            let message = format!("operator {symbol} not defined on values of type {ty}");
            return position.semantic(message);
        }
        if matches!(op, BinaryOp::Divide | BinaryOp::Remainder)
            && rhs.number().is_some_and(Number::is_zero)
            && (ty.is_integer() || lhs.number().is_some())
        {
            return rhs.position.semantic("division by zero");
        }

        if let (OperandKind::Constant(lhs), OperandKind::Constant(rhs)) = (&lhs.kind, &rhs.kind) {
            return fold(position, op, ty, lhs, rhs);
        }
        if !ty.is_scalar() {
            let value = self.typed_binary(op, ty, lhs, rhs);
            return Ok(Operand { position, ..value });
        }
        if ty.is_untyped() {
            if op.is_comparison() {
                // Nothing decides on a type, so both get the default one.
                let ty = ty.default();
                lhs = convert(self, lhs, ty, "comparison")?;
                rhs = convert(self, rhs, ty, "comparison")?;
                return self.binary(position, op, lhs, rhs);
            }
            let lhs_position = lhs.position;
            let (Some(lhs), Some(rhs)) = (lhs.into_untyped(), rhs.into_untyped()) else {
                return lhs_position.semantic("invalid operation");
            };
            let tree = Untyped::Binary(position, op, Box::new(lhs), Box::new(rhs));
            return Ok(Operand {
                position,
                ty,
                kind: OperandKind::Untyped(tree),
                is_addressable: false,
            });
        }
        let value = binary_value(self, position, op, ty, value_of(lhs), value_of(rhs));
        let ty = if op.is_comparison() {
            GoType::UntypedBool
        } else {
            ty
        };
        Ok(Operand::value(position, ty, value))
    }

    fn shift(
        &mut self,
        position: Position,
        op: BinaryOp,
        lhs: Operand,
        mut rhs: Operand,
    ) -> Result<Operand> {
        if [lhs.ty, rhs.ty]
            .iter()
            .any(|ty| matches!(ty, GoType::Parameter(_)))
        {
            for operand in [&lhs, &rhs] {
                if !self.types.all(operand.ty, GoType::is_integer) {
                    let ty = self.types.name(operand.ty);
                    let message = format!("shift of type {ty} must be integer");
                    return operand.position.semantic(message);
                }
            }
            return Ok(self.open_result(position, lhs.ty.default()));
        }
        // A constant without a type can be an integer even if it is written like `1.0`.
        let is_integer = |operand: &Operand| {
            let ty = operand.ty;
            let number = operand.number();
            ty.is_integer() || (ty.is_untyped() && number.is_some_and(Number::is_integer))
        };
        if !is_integer(&rhs) {
            let message = format!("shift count of type {} must be integer", rhs.ty);
            return rhs.position.semantic(message);
        }
        if !is_integer(&lhs) {
            let message = format!("shifted operand of type {} must be integer", lhs.ty);
            return lhs.position.semantic(message);
        }
        if rhs.number().is_some_and(Number::is_negative) {
            return rhs.position.semantic("negative shift count");
        }
        if rhs.ty.is_untyped() {
            rhs = convert(self, rhs, GoType::Uint, "shift")?;
        }

        if let (Some(number), Some(count)) = (lhs.number(), rhs.number()) {
            if *count > MAXIMUM_SHIFT.into() {
                return rhs
                    .position
                    .semantic(format!("invalid shift count {count}"));
            }
            let count = count.low_bits().unsigned_abs() as usize;
            let number = if op == BinaryOp::ShiftLeft {
                number.shift_left(count)
            } else {
                number.shift_right(count)
            };
            let ty = match lhs.ty {
                GoType::UntypedFloat => GoType::UntypedInt,
                ty => ty,
            };
            return number_constant(position, ty, Some(number), "shift");
        }
        let (ty, count_type, lhs_position) = (lhs.ty, rhs.ty, lhs.position);
        let count = value_of(rhs);
        if !ty.is_untyped() {
            let value = self.shift_value(position, op, ty, value_of(lhs), count, count_type);
            return Ok(Operand::value(position, ty, value));
        }
        let Some(tree) = lhs.into_untyped() else {
            return lhs_position.semantic("invalid operation");
        };
        let tree = Untyped::Shift(position, op, Box::new(tree), Box::new(count), count_type);
        Ok(Operand {
            position,
            ty,
            kind: OperandKind::Untyped(tree),
            is_addressable: false,
        })
    }

    /// Creates the code for operations whose type is now known.
    fn typed(&mut self, tree: Untyped, ty: GoType) -> Result<hir::Expression> {
        match tree {
            Untyped::Constant(position, number) => {
                let number = represent(position, ty, &number)?;
                let constant = Value::Number(number);
                Ok(value_of(Operand::constant(position, ty, constant)))
            }
            Untyped::Shift(position, op, lhs, count, count_type) => {
                if !ty.is_integer() {
                    let message = format!("shifted operand of type {ty} must be integer");
                    return position.semantic(message);
                }
                let lhs = self.typed(*lhs, ty)?;
                Ok(self.shift_value(position, op, ty, lhs, *count, count_type))
            }
            Untyped::Unary(position, op, operand) => {
                if op == UnaryOp::Complement && !ty.is_integer() {
                    let message = format!("operator ^ not defined on a value of type {ty}");
                    return position.semantic(message);
                }
                let operand = self.typed(*operand, ty)?;
                Ok(unary_value(position, op, ty, operand))
            }
            Untyped::Binary(position, op, lhs, rhs) => {
                let lhs = self.typed(*lhs, ty)?;
                let rhs = self.typed(*rhs, ty)?;
                Ok(binary_value(self, position, op, ty, lhs, rhs))
            }
        }
    }

    /// Shifts by any count. NIR only looks at the lowest bits of it, but in Go, all bits can be
    /// shifted out.
    fn shift_value(
        &mut self,
        position: Position,
        op: BinaryOp,
        ty: GoType,
        lhs: hir::Expression,
        count: hir::Expression,
        count_type: GoType,
    ) -> hir::Expression {
        let make = |ty, kind| expression(position, ty, kind);
        let number = |ty: GoType, value: u32| {
            let constant = ty.constant(&i64::from(value).into());
            make(ty.nir(), ExpressionKind::Constant(constant))
        };
        let mut statements = Vec::new();
        let lhs = self.keep(lhs, &mut statements);
        let count = self.keep(count, &mut statements);
        let compare = |predicate, rhs| {
            let kind =
                ExpressionKind::CompareInt(predicate, Box::new(count.clone()), Box::new(rhs));
            make(Type::Bool, kind)
        };
        if !count_type.is_unsigned() {
            statements.push(hir::Statement::If {
                condition: compare(IntPredicate::Slt, number(count_type, 0)),
                then_body: self.panic_with(position, "runtime error: negative shift amount"),
                else_body: Vec::new(),
            });
        }
        // Even an `i8` can represent the number of bits.
        let bits = ty.bits();
        let is_within = compare(IntPredicate::Ult, number(count_type, bits));
        let amount = cast(count.clone(), count_type, ty);
        let choose = |value, otherwise| {
            let kind = ExpressionKind::Conditional(
                Box::new(is_within),
                Box::new(value),
                Box::new(otherwise),
            );
            make(ty.nir(), kind)
        };
        let shift = |op, amount| {
            let kind = ExpressionKind::Binary(op, Box::new(lhs), Box::new(amount));
            make(ty.nir(), kind)
        };
        let value = match op {
            BinaryOp::ShiftLeft => choose(shift(Nir::Shl, amount), number(ty, 0)),
            _ if ty.is_unsigned() => choose(shift(Nir::LShr, amount), number(ty, 0)),
            // Only copies of the sign remain.
            _ => shift(Nir::AShr, choose(amount, number(ty, bits - 1))),
        };
        make(
            ty.nir(),
            ExpressionKind::Sequence(statements, Box::new(value)),
        )
    }
}

/// Converts between numeric types that are not untyped.
pub(crate) fn cast(value: hir::Expression, from: GoType, to: GoType) -> hir::Expression {
    match from.conversion_to(to) {
        Some(op) => hir::Expression {
            ty: Some(to.nir()),
            location: value.location,
            kind: ExpressionKind::Convert(op, Box::new(value)),
        },
        None => value,
    }
}

fn unary_value(
    position: Position,
    op: UnaryOp,
    ty: GoType,
    value: hir::Expression,
) -> hir::Expression {
    let number = |number: i64| {
        let constant = ty.constant(&number.into());
        Box::new(expression(
            position,
            ty.nir(),
            ExpressionKind::Constant(constant),
        ))
    };
    let kind = match op {
        UnaryOp::Plus => return value,
        UnaryOp::Not => {
            let truth = ExpressionKind::Constant(Constant::Bool(true));
            let truth = expression(position, Type::Bool, truth);
            ExpressionKind::Binary(Nir::Xor, Box::new(value), Box::new(truth))
        }
        UnaryOp::Negate if ty.is_float() => ExpressionKind::FloatNegate(Box::new(value)),
        UnaryOp::Negate => ExpressionKind::Binary(Nir::Sub, number(0), Box::new(value)),
        UnaryOp::Complement => ExpressionKind::Binary(Nir::Xor, Box::new(value), number(-1)),
    };
    expression(position, ty.nir(), kind)
}

/// Creates the code for an operation other than a shift on two values of a type.
pub(crate) fn binary_value(
    checker: &Checker<'_>,
    position: Position,
    op: BinaryOp,
    ty: GoType,
    lhs: hir::Expression,
    rhs: hir::Expression,
) -> hir::Expression {
    let (lhs, rhs) = (Box::new(lhs), Box::new(rhs));
    if op.is_comparison() {
        let kind = if ty.is_float() {
            let predicate = match op {
                BinaryOp::Equal => FloatPredicate::Eq,
                BinaryOp::NotEqual => FloatPredicate::Ne,
                BinaryOp::Less => FloatPredicate::Lt,
                BinaryOp::LessOrEqual => FloatPredicate::Le,
                BinaryOp::Greater => FloatPredicate::Gt,
                _ => FloatPredicate::Ge,
            };
            ExpressionKind::CompareFloat(predicate, lhs, rhs)
        } else {
            let predicate = match (op, ty.is_unsigned()) {
                (BinaryOp::Equal, _) => IntPredicate::Eq,
                (BinaryOp::NotEqual, _) => IntPredicate::Ne,
                (BinaryOp::Less, false) => IntPredicate::Slt,
                (BinaryOp::LessOrEqual, false) => IntPredicate::Sle,
                (BinaryOp::Greater, false) => IntPredicate::Sgt,
                (_, false) => IntPredicate::Sge,
                (BinaryOp::Less, true) => IntPredicate::Ult,
                (BinaryOp::LessOrEqual, true) => IntPredicate::Ule,
                (BinaryOp::Greater, true) => IntPredicate::Ugt,
                (_, true) => IntPredicate::Uge,
            };
            ExpressionKind::CompareInt(predicate, lhs, rhs)
        };
        return expression(position, Type::Bool, kind);
    }
    let is_float = ty.is_float();
    let is_unsigned = ty.is_unsigned();
    let nir = match op {
        BinaryOp::And => {
            return expression(position, Type::Bool, ExpressionKind::And(lhs, rhs));
        }
        BinaryOp::Or => return expression(position, Type::Bool, ExpressionKind::Or(lhs, rhs)),
        BinaryOp::Add if is_float => Nir::FAdd,
        BinaryOp::Add => Nir::Add,
        BinaryOp::Subtract if is_float => Nir::FSub,
        BinaryOp::Subtract => Nir::Sub,
        BinaryOp::Multiply if is_float => Nir::FMul,
        BinaryOp::Multiply => Nir::Mul,
        BinaryOp::Divide if is_float => Nir::FDiv,
        BinaryOp::Divide | BinaryOp::Remainder => {
            let op = match (op, is_unsigned) {
                (BinaryOp::Divide, false) => Nir::SDiv,
                (BinaryOp::Divide, true) => Nir::UDiv,
                (_, false) => Nir::SRem,
                (_, true) => Nir::URem,
            };
            let kind = ExpressionKind::CheckedDivide {
                op,
                lhs,
                rhs,
                on_zero: checker.panic_with(position, "runtime error: integer divide by zero"),
            };
            return expression(position, ty.nir(), kind);
        }
        BinaryOp::BitAnd => Nir::And,
        BinaryOp::BitOr => Nir::Or,
        BinaryOp::BitAndNot => {
            let rhs = unary_value(position, UnaryOp::Complement, ty, *rhs);
            let kind = ExpressionKind::Binary(Nir::And, lhs, Box::new(rhs));
            return expression(position, ty.nir(), kind);
        }
        _ => Nir::Xor,
    };
    expression(position, ty.nir(), ExpressionKind::Binary(nir, lhs, rhs))
}

/// Creates a numeric constant, unless it is beyond a limit.
fn number_constant(
    position: Position,
    ty: GoType,
    number: Option<Number>,
    operation: &str,
) -> Result<Operand> {
    let Some(number) = number else {
        return position.unsupported("constants this large or precise");
    };
    if ty.is_untyped() && ty.is_integer() && number.bits() > MAXIMUM_BITS {
        return position.semantic(format!("constant {operation} overflow"));
    }
    let number = represent(position, ty, &number)?;
    Ok(Operand::constant(position, ty, Value::Number(number)))
}

/// Computes an operation other than a shift on constants of the same type.
fn fold(position: Position, op: BinaryOp, ty: GoType, lhs: &Value, rhs: &Value) -> Result<Operand> {
    if op.is_comparison() {
        let order = match (lhs, rhs) {
            (Value::Bool(lhs), Value::Bool(rhs)) => lhs.cmp(rhs),
            (Value::Text(lhs), Value::Text(rhs)) => lhs.cmp(rhs),
            (Value::Number(lhs), Value::Number(rhs)) => lhs.cmp(rhs),
            _ => return position.semantic("mismatched types"),
        };
        let result = match op {
            BinaryOp::Equal => order.is_eq(),
            BinaryOp::NotEqual => order.is_ne(),
            BinaryOp::Less => order.is_lt(),
            BinaryOp::LessOrEqual => order.is_le(),
            BinaryOp::Greater => order.is_gt(),
            _ => order.is_ge(),
        };
        return Ok(Operand::constant(
            position,
            GoType::UntypedBool,
            Value::Bool(result),
        ));
    }
    let (lhs, rhs) = match (lhs, rhs) {
        (Value::Bool(lhs), Value::Bool(rhs)) => {
            let result = if op == BinaryOp::And {
                *lhs && *rhs
            } else {
                *lhs || *rhs
            };
            return Ok(Operand::constant(position, ty, Value::Bool(result)));
        }
        (Value::Text(lhs), Value::Text(rhs)) => {
            if lhs.len() + rhs.len() > MAXIMUM_TEXT {
                return position.unsupported("constant strings this long");
            }
            let text = [&lhs[..], &rhs[..]].concat();
            return Ok(Operand::constant(position, ty, Value::Text(text)));
        }
        (Value::Number(lhs), Value::Number(rhs)) => (lhs, rhs),
        _ => return position.semantic("mismatched types"),
    };
    let (number, operation) = match op {
        BinaryOp::Add => (lhs.add(rhs), "addition"),
        BinaryOp::Subtract => (lhs.subtract(rhs), "subtraction"),
        BinaryOp::Multiply => (lhs.multiply(rhs), "multiplication"),
        BinaryOp::Divide if ty.is_float() => (lhs.divide(rhs), "division"),
        BinaryOp::Divide => (Some(lhs.divide_integers(rhs).0), "division"),
        BinaryOp::Remainder => (Some(lhs.divide_integers(rhs).1), "remainder"),
        BinaryOp::BitAnd => (Some(lhs.combine(BitOp::And, rhs)), "operation"),
        BinaryOp::BitOr => (Some(lhs.combine(BitOp::Or, rhs)), "operation"),
        BinaryOp::BitAndNot => (Some(lhs.combine(BitOp::AndNot, rhs)), "operation"),
        _ => (Some(lhs.combine(BitOp::Xor, rhs)), "operation"),
    };
    number_constant(position, ty, number, operation)
}
