//! Builds HIR for operations on values whose types are already known.

use neon_abi::runtime::{self, RuntimeFunction};
use neon_hir as hir;
use neon_nir::{Constant, FloatPredicate, IntPredicate, Type};

use crate::ast::{BinaryOp, UnaryOp};
use crate::check::{Joined, Piece, Result};
use crate::error::Position;
use crate::fold::{constant_value, fold, integer_value};
use crate::types::{JavaType, OBJECT};

pub(crate) fn expression(ty: Type, kind: hir::ExpressionKind) -> hir::Expression {
    hir::Expression {
        ty: Some(ty),
        kind,
        location: None,
    }
}

pub(crate) fn constant(value: Constant) -> hir::Expression {
    expression(value.ty(), hir::ExpressionKind::Constant(value))
}

/// Creates a constant string.
pub(crate) fn string(units: &[u16]) -> hir::Expression {
    let bytes = units.iter().flat_map(|unit| unit.to_le_bytes()).collect();
    let kind = hir::ExpressionKind::DataArray(JavaType::String.heap_type(), bytes);
    expression(JavaType::String.nir(), kind)
}

/// Returns the contents of a constant string.
pub(crate) fn string_value(value: &hir::Expression) -> Option<Vec<u16>> {
    match &value.kind {
        hir::ExpressionKind::DataArray(_, bytes) => Some(
            bytes
                .as_chunks()
                .0
                .iter()
                .map(|&unit| u16::from_le_bytes(unit))
                .collect(),
        ),
        _ => None,
    }
}

pub(crate) fn join(left: hir::Expression, right: hir::Expression) -> hir::Expression {
    let kind = hir::ExpressionKind::RuntimeCall(&runtime::JAVA_JOIN, vec![left, right]);
    expression(JavaType::String.nir(), kind)
}

/// Adds an operand of `+` to a text. Constants become part of the text around them.
pub(crate) fn add_pieces(
    operand: Joined,
    position: Position,
    pieces: &mut Vec<Piece>,
) -> Result<()> {
    let added = match operand {
        Joined::Text(added) => added,
        Joined::Value(ty, _) if ty.element().is_some() => {
            return position.unsupported(format!("joining {ty} to text"));
        }
        Joined::Value(ty, value) => {
            let text = match (ty, constant_value(&value), string_value(&value)) {
                (_, _, Some(units)) => Some(units),
                (_, Some(Constant::NullRef(_)), _) => Some("null".encode_utf16().collect()),
                (JavaType::Char, Some(Constant::I16(unit)), _) => Some(vec![unit.cast_unsigned()]),
                (JavaType::Boolean, Some(Constant::Bool(value)), _) => {
                    Some(value.to_string().encode_utf16().collect())
                }
                // Floating-point numbers are left to the runtime, which knows how
                // Java formats them.
                _ => integer_value(&value).map(|value| value.to_string().encode_utf16().collect()),
            };
            vec![text.map_or(Piece::Value(ty, value), Piece::Text)]
        }
    };
    for piece in added {
        match (pieces.last_mut(), piece) {
            (Some(Piece::Text(last)), Piece::Text(units)) => last.extend(units),
            (_, piece) => pieces.push(piece),
        }
    }
    Ok(())
}

pub(crate) fn compare(
    predicate: IntPredicate,
    lhs: hir::Expression,
    rhs: hir::Expression,
) -> hir::Expression {
    let kind = hir::ExpressionKind::CompareInt(predicate, Box::new(lhs), Box::new(rhs));
    expression(Type::Bool, kind)
}

/// Reads the length of an array that is not null, as an `int`.
pub(crate) fn array_length(array: hir::Expression) -> hir::Expression {
    let kind = hir::ExpressionKind::ArrayLength(Box::new(array));
    convert(expression(Type::I64, kind), JavaType::Long, JavaType::Int)
}

/// Reads an element at an `int` index that is known to be valid.
pub(crate) fn array_get(
    array: hir::Expression,
    index: hir::Expression,
    ty: JavaType,
) -> hir::Expression {
    array_element(array, convert(index, JavaType::Int, JavaType::Long), ty)
}

/// Reads an element at an `i64` index that is known to be valid.
pub(crate) fn array_element(
    array: hir::Expression,
    index: hir::Expression,
    ty: JavaType,
) -> hir::Expression {
    let kind = hir::ExpressionKind::ArrayGet(Box::new(array), Box::new(index));
    as_type(expression(ty.stored().nir(), kind), ty)
}

/// Creates a statement that assigns an element at an `i64` index that is known to be valid.
/// The array must be able to hold the value.
pub(crate) fn array_set(
    array: hir::Expression,
    index: hir::Expression,
    value: hir::Expression,
    ty: JavaType,
) -> hir::Statement {
    let value = Box::new(as_type(value, ty.stored()));
    let kind = hir::ExpressionKind::ArraySet(Box::new(array), Box::new(index), value);
    hir::Statement::Expression(expression(ty.stored().nir(), kind))
}

/// Converts between types that are the same, both numeric, or both references. The
/// object must be known to have the new type.
pub(crate) fn convert(value: hir::Expression, from: JavaType, to: JavaType) -> hir::Expression {
    if from == JavaType::Null && to != JavaType::Null {
        let null = constant(to.zero());
        return if constant_value(&value).is_some() {
            null
        } else {
            sequence(vec![hir::Statement::Expression(value)], null)
        };
    }
    if from.is_reference() {
        if from.nir() == to.nir() {
            return value;
        }
        let location = value.location;
        let kind = hir::ExpressionKind::Cast(Box::new(value));
        return hir::Expression {
            ty: Some(to.nir()),
            kind,
            location,
        };
    }
    from.conversion_to(to)
        .into_iter()
        .fold(value, |value, (op, ty)| {
            let location = value.location;
            let kind = hir::ExpressionKind::Convert(op, Box::new(value));
            fold(hir::Expression {
                ty: Some(ty),
                kind,
                location,
            })
        })
}

/// Converts a value as a cast does.
pub(crate) fn cast(
    value: hir::Expression,
    from: JavaType,
    to: JavaType,
    position: Position,
) -> Result<hir::Expression> {
    if !from.widens_to(to) && !(from.is_numeric() && to.is_numeric()) {
        return position.semantic(format!("cannot convert {from} to {to}"));
    }
    Ok(convert(value, from, to))
}

/// Converts a value as an assignment does: by widening, or by narrowing a
/// constant that fits.
pub(crate) fn assignable(
    value: hir::Expression,
    from: JavaType,
    to: JavaType,
    position: Position,
) -> Result<hir::Expression> {
    if from.widens_to(to) || narrows((from, integer_value(&value)), to) {
        Ok(convert(value, from, to))
    } else {
        position.semantic(format!("cannot convert {from} to {to} implicitly"))
    }
}

/// Whether a constant of a type up to `int` fits into a smaller type.
pub(crate) fn narrows((from, value): (JavaType, Option<i64>), to: JavaType) -> bool {
    let Some(value) = value else {
        return false;
    };
    let value = if from == JavaType::Char {
        value & 0xffff
    } else {
        value
    };
    from.is_integral()
        && from != JavaType::Long
        && to
            .small_range()
            .is_some_and(|(low, high)| (low..=high).contains(&value))
}

/// The type of `?:` between primitive types, given their constant values.
pub(crate) fn conditional_type(
    left: (JavaType, Option<i64>),
    right: (JavaType, Option<i64>),
) -> Option<JavaType> {
    if left.0 == right.0 {
        return Some(left.0);
    }
    if !left.0.is_numeric() || !right.0.is_numeric() {
        return None;
    }
    let mut kinds = [left.0, right.0];
    kinds.sort_by_key(|&ty| ty != JavaType::Byte);
    if kinds == [JavaType::Byte, JavaType::Short] {
        return Some(JavaType::Short);
    }
    for (constant, other) in [(left, right), (right, left)] {
        if constant.0 == JavaType::Int && narrows(constant, other.0) {
            return Some(other.0);
        }
    }
    Some(left.0.promoted_with(right.0))
}

pub(crate) fn unary(
    position: Position,
    op: UnaryOp,
    ty: JavaType,
    operand: hir::Expression,
) -> Result<(JavaType, hir::Expression)> {
    let is_valid = match op {
        UnaryOp::Not => ty == JavaType::Boolean,
        UnaryOp::Complement => ty.is_integral(),
        UnaryOp::Plus | UnaryOp::Minus => ty.is_numeric(),
    };
    if !is_valid {
        return position.semantic(format!("this operator does not apply to {ty}"));
    }
    let promoted = ty.promoted();
    let operand = convert(operand, ty, promoted);
    let integer = |value: i8| match promoted {
        JavaType::Long => constant(Constant::I64(value.into())),
        _ => constant(Constant::I32(value.into())),
    };
    let kind = match op {
        UnaryOp::Plus => return Ok((promoted, operand)),
        UnaryOp::Not => hir::ExpressionKind::Binary(
            neon_nir::BinaryOp::Xor,
            Box::new(operand),
            Box::new(constant(Constant::Bool(true))),
        ),
        UnaryOp::Complement => hir::ExpressionKind::Binary(
            neon_nir::BinaryOp::Xor,
            Box::new(operand),
            Box::new(integer(-1)),
        ),
        UnaryOp::Minus if promoted.is_floating() => {
            hir::ExpressionKind::FloatNegate(Box::new(operand))
        }
        UnaryOp::Minus => hir::ExpressionKind::Binary(
            neon_nir::BinaryOp::Sub,
            Box::new(integer(0)),
            Box::new(operand),
        ),
    };
    Ok((promoted, fold(expression(promoted.nir(), kind))))
}

/// Checks any binary operator except `&&` and `||`. What a division by zero does is left
/// open.
pub(crate) fn binary(
    position: Position,
    op: BinaryOp,
    (left, lhs): (JavaType, hir::Expression),
    (right, rhs): (JavaType, hir::Expression),
) -> Result<(JavaType, hir::Expression)> {
    use neon_nir::BinaryOp as Nir;

    let is_comparable = left.can_be(right);
    if left.is_reference() && right.is_reference() && is_comparable {
        let ty = if left.widens_to(right) {
            right
        } else if right.widens_to(left) {
            left
        } else {
            OBJECT
        };
        let predicate = match op {
            BinaryOp::Equal => Some(IntPredicate::Eq),
            BinaryOp::NotEqual => Some(IntPredicate::Ne),
            _ => None,
        };
        if let Some(predicate) = predicate {
            let value = compare(predicate, convert(lhs, left, ty), convert(rhs, right, ty));
            return Ok((JavaType::Boolean, value));
        }
    }

    let is_shift = matches!(
        op,
        BinaryOp::ShiftLeft | BinaryOp::ShiftRight | BinaryOp::ShiftRightUnsigned
    );
    let is_bitwise = matches!(op, BinaryOp::BitAnd | BinaryOp::BitOr | BinaryOp::BitXor);
    let is_equality = matches!(op, BinaryOp::Equal | BinaryOp::NotEqual);
    let is_boolean = left == JavaType::Boolean && right == JavaType::Boolean;
    let is_valid = match (left.is_numeric(), right.is_numeric()) {
        (true, true) => !(is_shift || is_bitwise) || (left.is_integral() && right.is_integral()),
        _ => is_boolean && (is_bitwise || is_equality),
    };
    if !is_valid {
        return position.semantic(format!(
            "this operator does not apply to {left} and {right}"
        ));
    }

    // Shifts take their type from the left operand alone. Only the low bits of the
    // distance count, so converting it to that type is harmless.
    let ty = if is_boolean {
        JavaType::Boolean
    } else if is_shift {
        left.promoted()
    } else {
        left.promoted_with(right)
    };
    let lhs = Box::new(convert(lhs, left, ty));
    let rhs = Box::new(convert(rhs, right, ty));

    let comparison = match op {
        BinaryOp::Equal => Some((IntPredicate::Eq, FloatPredicate::Eq)),
        BinaryOp::NotEqual => Some((IntPredicate::Ne, FloatPredicate::Ne)),
        BinaryOp::Less => Some((IntPredicate::Slt, FloatPredicate::Lt)),
        BinaryOp::LessEqual => Some((IntPredicate::Sle, FloatPredicate::Le)),
        BinaryOp::Greater => Some((IntPredicate::Sgt, FloatPredicate::Gt)),
        BinaryOp::GreaterEqual => Some((IntPredicate::Sge, FloatPredicate::Ge)),
        _ => None,
    };
    if let Some((int, float)) = comparison {
        let kind = if ty.is_floating() {
            hir::ExpressionKind::CompareFloat(float, lhs, rhs)
        } else {
            hir::ExpressionKind::CompareInt(int, lhs, rhs)
        };
        return Ok((JavaType::Boolean, fold(expression(Type::Bool, kind))));
    }

    let (int, float) = match op {
        BinaryOp::Add => (Nir::Add, Nir::FAdd),
        BinaryOp::Subtract => (Nir::Sub, Nir::FSub),
        BinaryOp::Multiply => (Nir::Mul, Nir::FMul),
        BinaryOp::Divide => (Nir::SDiv, Nir::FDiv),
        BinaryOp::Remainder => (Nir::SRem, Nir::FRem),
        BinaryOp::ShiftLeft => (Nir::Shl, Nir::Shl),
        BinaryOp::ShiftRight => (Nir::AShr, Nir::AShr),
        BinaryOp::ShiftRightUnsigned => (Nir::LShr, Nir::LShr),
        BinaryOp::BitAnd => (Nir::And, Nir::And),
        BinaryOp::BitOr => (Nir::Or, Nir::Or),
        _ => (Nir::Xor, Nir::Xor),
    };
    let kind = if ty.is_floating() {
        hir::ExpressionKind::Binary(float, lhs, rhs)
    } else if matches!(op, BinaryOp::Divide | BinaryOp::Remainder) {
        hir::ExpressionKind::CheckedDivide {
            op: int,
            lhs,
            rhs,
            on_zero: Vec::new(),
        }
    } else {
        hir::ExpressionKind::Binary(int, lhs, rhs)
    };
    Ok((ty, fold(expression(ty.nir(), kind))))
}

/// Runs statements before evaluating an expression.
pub(crate) fn sequence(statements: Vec<hir::Statement>, value: hir::Expression) -> hir::Expression {
    if statements.is_empty() {
        return value;
    }
    hir::Expression {
        ty: value.ty,
        location: value.location,
        kind: hir::ExpressionKind::Sequence(statements, Box::new(value)),
    }
}

pub(crate) fn runtime_statement(
    function: &'static RuntimeFunction,
    arguments: Vec<hir::Expression>,
) -> hir::Statement {
    hir::Statement::Expression(hir::Expression {
        ty: None,
        kind: hir::ExpressionKind::RuntimeCall(function, arguments),
        location: None,
    })
}

/// Prints constant text.
pub(crate) fn print_text(units: &[u16]) -> hir::Statement {
    // Halves of characters may be completed by what is printed before or after.
    let Ok(text) = String::from_utf16(units) else {
        return runtime_statement(&runtime::JAVA_PRINT_STRING, vec![string(units)]);
    };
    let length = i64::try_from(text.len()).unwrap_or(i64::MAX);
    let arguments = vec![
        expression(Type::Ptr, hir::ExpressionKind::Data(text.into_bytes())),
        constant(Constant::I64(length)),
    ];
    runtime_statement(&runtime::PRINT_TEXT, arguments)
}

/// Prints a value the way Java converts it to text.
pub(crate) fn print_value(ty: JavaType, value: hir::Expression) -> hir::Statement {
    let (function, value) = match ty {
        JavaType::Boolean => {
            let op = neon_nir::ConvertOp::ZExt;
            let kind = hir::ExpressionKind::Convert(op, Box::new(value));
            (&runtime::PRINT_BOOL, expression(Type::I32, kind))
        }
        JavaType::Char => (&runtime::PRINT_UTF16, convert(value, ty, JavaType::Int)),
        JavaType::Float => (&runtime::JAVA_PRINT_F32, value),
        JavaType::String
        | JavaType::Class(_)
        | JavaType::Variable(_)
        | JavaType::Wildcard(..)
        | JavaType::Loose(_)
        | JavaType::Array(..)
        | JavaType::Null => (&runtime::JAVA_PRINT_STRING, value),
        JavaType::Double => (&runtime::JAVA_PRINT_F64, value),
        JavaType::Byte | JavaType::Short | JavaType::Int | JavaType::Long => {
            (&runtime::PRINT_I64, convert(value, ty, JavaType::Long))
        }
    };
    runtime_statement(function, vec![value])
}

/// The index that identifies a type at run time.
pub(crate) fn type_index(ty: JavaType) -> hir::Expression {
    expression(Type::I32, hir::ExpressionKind::TypeIndex(ty.heap_type()))
}

/// Changes the type of a reference to an object that is known to have the new type.
pub(crate) fn as_type(value: hir::Expression, ty: JavaType) -> hir::Expression {
    if !ty.is_reference() || value.ty == Some(ty.nir()) {
        return value;
    }
    let location = value.location;
    hir::Expression {
        ty: Some(ty.nir()),
        kind: hir::ExpressionKind::Cast(Box::new(value)),
        location,
    }
}
