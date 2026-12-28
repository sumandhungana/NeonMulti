//! Checks expressions and turns them into HIR.
//!
//! Constants are computed exactly. A shift like `1 << n` has no type until something around
//! it decides on one, so it stays a tree of its own until then.

use neon_abi::runtime;
use neon_hir as hir;
use neon_hir::{ExpressionKind, FunctionIndex};
use neon_nir::{BinaryOp as Nir, Constant, FloatPredicate, IntPredicate, Type};

use crate::ast::{self, BinaryOp, Literal, UnaryOp};
use crate::check::{Checker, Entity, Result, location};
use crate::error::Position;
use crate::number::{BitOp, Number};
use crate::statements::{runtime_call, text_arguments};
use crate::types::{GoType, Unrepresentable, Value};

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
}

#[derive(Debug, Clone)]
pub(crate) enum OperandKind {
    Constant(Value),
    /// A value of a type that is not untyped.
    Value(hir::Expression),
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
    fn constant(position: Position, ty: GoType, value: Value) -> Self {
        let kind = OperandKind::Constant(value);
        Self { position, ty, kind }
    }

    fn value(position: Position, ty: GoType, value: hir::Expression) -> Self {
        let kind = OperandKind::Value(value);
        Self { position, ty, kind }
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

/// Returns the code for an operand whose type is not untyped, and is not a string.
pub(crate) fn value_of(operand: Operand) -> hir::Expression {
    let constant = match operand.kind {
        OperandKind::Value(value) => return value,
        OperandKind::Constant(Value::Bool(value)) => Constant::Bool(value),
        OperandKind::Constant(Value::Number(number)) => operand.ty.constant(&number),
        // The callers have excluded these.
        OperandKind::Constant(Value::Text(_)) | OperandKind::Untyped(_) => Constant::Bool(false),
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
    if !operand.ty.is_untyped() || !ty.is_numeric() {
        let from = operand.ty;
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
        if operand.ty == ty {
            return Ok(operand);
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
                    Literal::Text(text) => (GoType::String, Value::Text(text.clone())),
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
            ast::ExpressionKind::Call(callee, arguments) => {
                self.call_value(position, callee, arguments)
            }
            ast::ExpressionKind::Select(..) => match self.format_function(source)? {
                Some(_) => position.unsupported("functions as values"),
                None => position.unsupported("fields and methods"),
            },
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
                self.unused.remove(&local);
                let value = expression(position, ty.nir(), ExpressionKind::Local(local));
                Ok(Operand::value(position, ty, value))
            }
            Some(Entity::Type(_)) => position.semantic(format!("{name} is not an expression")),
            Some(Entity::Function(_)) => position.unsupported("functions as values"),
            Some(Entity::Format(_)) => {
                position.semantic(format!("use of package {name} without selector"))
            }
            Some(Entity::Length) => position.semantic("len (built-in) must be called"),
            None => self.unknown(name, position),
        }
    }

    // Calls

    /// Returns the name of a function of the package `fmt`, if the expression is one.
    pub(crate) fn format_function<'e>(
        &mut self,
        callee: &'e ast::Expression,
    ) -> Result<Option<&'e str>> {
        match &callee.kind {
            ast::ExpressionKind::Group(inner) => self.format_function(inner),
            ast::ExpressionKind::Select(package, name) => match &package.kind {
                ast::ExpressionKind::Name(text) => match self.lookup(text) {
                    Some(Entity::Format(index)) => {
                        self.used_imports[index] = true;
                        Ok(Some(name))
                    }
                    Some(_) => Ok(None),
                    None => self.unknown(text, package.position),
                },
                _ => Ok(None),
            },
            _ => Ok(None),
        }
    }

    /// Returns the position of a function of the program, if the expression is one.
    pub(crate) fn called_function(&mut self, callee: &ast::Expression) -> Result<Option<usize>> {
        match &callee.kind {
            ast::ExpressionKind::Group(inner) => self.called_function(inner),
            ast::ExpressionKind::Name(name) => match self.lookup(name) {
                Some(Entity::Function(index)) => Ok(Some(index)),
                Some(_) => Ok(None),
                None => self.unknown(name, callee.position),
            },
            _ => Ok(None),
        }
    }

    pub(crate) fn call(
        &mut self,
        position: Position,
        index: usize,
        arguments: &[ast::Expression],
    ) -> Result<hir::Expression> {
        let count = self.functions[index].parameters.len();
        if arguments.len() != count {
            let what = if arguments.len() < count {
                "not enough"
            } else {
                "too many"
            };
            return position.semantic(format!("{what} arguments in call"));
        }
        let mut values = Vec::new();
        for (number, argument) in arguments.iter().enumerate() {
            let value = self.expression(argument)?;
            let ty = self.functions[index].parameters[number];
            values.push(value_of(self.assignable(value, ty, "argument")?));
        }
        Ok(hir::Expression {
            ty: self.functions[index].result.map(GoType::nir),
            kind: ExpressionKind::Call(FunctionIndex(index), values),
            location: Some(location(position)),
        })
    }

    fn call_value(
        &mut self,
        position: Position,
        callee: &ast::Expression,
        arguments: &[ast::Expression],
    ) -> Result<Operand> {
        if self.format_function(callee)?.is_some() {
            return position.unsupported("using the results of functions of `fmt`");
        }
        if let Some(index) = self.called_function(callee)? {
            let call = self.call(position, index, arguments)?;
            return match self.functions[index].result {
                Some(ty) => Ok(Operand::value(position, ty, call)),
                None => position.semantic("a call without a value is used as value"),
            };
        }
        let mut function = callee;
        while let ast::ExpressionKind::Group(inner) = &function.kind {
            function = inner;
        }
        let entity = match &function.kind {
            ast::ExpressionKind::Name(name) => self.lookup(name),
            _ => None,
        };
        if !matches!(entity, Some(Entity::Type(_) | Entity::Length)) {
            let callee = self.expression(callee)?;
            let message = format!("cannot call a value of type {}", callee.ty);
            return position.semantic(message);
        }
        let [argument] = arguments else {
            return position.semantic("a conversion or `len` needs exactly one argument");
        };
        let argument = self.expression(argument)?;
        if let Some(Entity::Type(ty)) = entity {
            return self.conversion(position, argument, ty);
        }
        match argument.kind {
            OperandKind::Constant(Value::Text(text)) => {
                let length = Value::Number((text.len() as i64).into());
                Ok(Operand::constant(position, GoType::Int, length))
            }
            _ => position.semantic(format!("invalid argument of type {} for len", argument.ty)),
        }
    }

    /// Converts a value to a type explicitly.
    fn conversion(&mut self, position: Position, operand: Operand, ty: GoType) -> Result<Operand> {
        let from = operand.ty;
        if from == ty {
            return Ok(Operand {
                position,
                ..operand
            });
        }
        if from.is_integer() && ty == GoType::String {
            return position.unsupported("converting numbers to strings");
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

    // Operators

    fn unary(&mut self, position: Position, op: UnaryOp, operand: Operand) -> Result<Operand> {
        let ty = operand.ty;
        let is_defined = match op {
            UnaryOp::Plus | UnaryOp::Negate => ty.is_numeric(),
            UnaryOp::Not => ty == GoType::Bool,
            UnaryOp::Complement => ty.is_integer(),
        };
        if !is_defined {
            let symbol = match op {
                UnaryOp::Plus => "+",
                UnaryOp::Negate => "-",
                UnaryOp::Not => "!",
                UnaryOp::Complement => "^",
            };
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
            }),
            OperandKind::Value(value) => {
                let value = unary_value(position, op, ty, value);
                Ok(Operand::value(position, ty, value))
            }
            // No operator is defined on strings.
            OperandKind::Constant(Value::Text(_)) => Ok(operand),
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
        let ty = lhs.ty;
        if ty != rhs.ty {
            let message = format!("mismatched types {ty} and {} for {symbol}", rhs.ty);
            return position.semantic(message);
        }
        let is_defined = match op {
            BinaryOp::Equal | BinaryOp::NotEqual => true,
            BinaryOp::And | BinaryOp::Or => ty == GoType::Bool,
            BinaryOp::Add => ty != GoType::Bool,
            BinaryOp::Subtract | BinaryOp::Multiply | BinaryOp::Divide => ty.is_numeric(),
            _ if op.is_comparison() => ty != GoType::Bool,
            _ => ty.is_integer(),
        };
        if !is_defined {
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
            });
        }
        let value = binary_value(position, op, ty, value_of(lhs), value_of(rhs));
        let ty = if op.is_comparison() { GoType::Bool } else { ty };
        Ok(Operand::value(position, ty, value))
    }

    fn shift(
        &mut self,
        position: Position,
        op: BinaryOp,
        lhs: Operand,
        mut rhs: Operand,
    ) -> Result<Operand> {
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
                Ok(binary_value(position, op, ty, lhs, rhs))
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
                then_body: panic(position, "runtime error: negative shift amount"),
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

/// Ends the program with a message.
fn panic(position: Position, message: &str) -> Vec<hir::Statement> {
    let arguments = text_arguments(message.as_bytes());
    vec![
        runtime_call(position, &runtime::GO_PANIC, arguments),
        hir::Statement::Unreachable,
    ]
}

/// Converts between numeric types that are not untyped.
fn cast(value: hir::Expression, from: GoType, to: GoType) -> hir::Expression {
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
fn binary_value(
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
                on_zero: panic(position, "runtime error: integer divide by zero"),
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
            GoType::Bool,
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
