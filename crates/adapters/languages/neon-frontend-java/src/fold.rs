//! Evaluates constant expressions.
//!
//! Some of Java's typing and reachability rules depend on which expressions are
//! constant and on their values, so this must neither miss any nor add any.

use neon_hir::{Expression, ExpressionKind};
use neon_nir::{BinaryOp, Constant, ConvertOp, FloatPredicate, IntPredicate, Type};

/// Returns the value of a constant expression.
pub(crate) fn constant_value(expression: &Expression) -> Option<Constant> {
    match expression.kind {
        ExpressionKind::Constant(constant) => Some(constant),
        _ => None,
    }
}

/// Returns the value of an integer or `bool` constant, sign-extended.
pub(crate) fn integer_value(expression: &Expression) -> Option<i64> {
    constant_value(expression).and_then(integer)
}

const fn integer(constant: Constant) -> Option<i64> {
    Some(match constant {
        Constant::Bool(value) => value as i64,
        Constant::I8(value) => value as i64,
        Constant::I16(value) => value as i64,
        Constant::I32(value) => value as i64,
        Constant::I64(value) => value,
        _ => return None,
    })
}

/// Replaces an operation whose operands are constant with its result.
pub(crate) fn fold(mut expression: Expression) -> Expression {
    let pair = |lhs, rhs| Some((constant_value(lhs)?, constant_value(rhs)?));
    let value = match &expression.kind {
        ExpressionKind::Binary(op, lhs, rhs)
        | ExpressionKind::CheckedDivide { op, lhs, rhs, .. } => {
            pair(lhs, rhs).and_then(|(lhs, rhs)| binary(*op, lhs, rhs))
        }
        ExpressionKind::CompareInt(predicate, lhs, rhs) => {
            pair(lhs, rhs).and_then(|(lhs, rhs)| compare_int(*predicate, lhs, rhs))
        }
        ExpressionKind::CompareFloat(predicate, lhs, rhs) => {
            pair(lhs, rhs).and_then(|(lhs, rhs)| compare_float(*predicate, lhs, rhs))
        }
        ExpressionKind::And(lhs, rhs) => match pair(lhs, rhs) {
            Some((Constant::Bool(lhs), Constant::Bool(rhs))) => Some(Constant::Bool(lhs && rhs)),
            _ => None,
        },
        ExpressionKind::Or(lhs, rhs) => match pair(lhs, rhs) {
            Some((Constant::Bool(lhs), Constant::Bool(rhs))) => Some(Constant::Bool(lhs || rhs)),
            _ => None,
        },
        ExpressionKind::Conditional(condition, then_value, else_value) => {
            match (constant_value(condition), pair(then_value, else_value)) {
                (Some(Constant::Bool(true)), Some((value, _)))
                | (Some(Constant::Bool(false)), Some((_, value))) => Some(value),
                _ => None,
            }
        }
        ExpressionKind::FloatNegate(operand) => match constant_value(operand) {
            Some(Constant::F32(value)) => Some(Constant::F32(-value)),
            Some(Constant::F64(value)) => Some(Constant::F64(-value)),
            _ => None,
        },
        ExpressionKind::Convert(op, operand) => match (constant_value(operand), expression.ty) {
            (Some(value), Some(ty)) => convert(*op, value, ty),
            _ => None,
        },
        ExpressionKind::Constant(_)
        | ExpressionKind::Data(_)
        | ExpressionKind::Local(_)
        | ExpressionKind::Assign(..)
        | ExpressionKind::Exchange(..)
        | ExpressionKind::Global(_)
        | ExpressionKind::AssignGlobal(..)
        | ExpressionKind::ExchangeGlobal(..)
        | ExpressionKind::Sequence(..)
        | ExpressionKind::TypeOf(_)
        | ExpressionKind::TypeIndex(_)
        | ExpressionKind::InstanceOf(..)
        | ExpressionKind::Cast(_)
        | ExpressionKind::NewObject(_)
        | ExpressionKind::GetField(..)
        | ExpressionKind::SetField(..)
        | ExpressionKind::NewArray(..)
        | ExpressionKind::DataArray(..)
        | ExpressionKind::ArrayLength(_)
        | ExpressionKind::ArrayGet(..)
        | ExpressionKind::ArraySet(..)
        | ExpressionKind::RuntimeCall(..)
        | ExpressionKind::Call(..) => None,
    };
    if let Some(constant) = value {
        expression.kind = ExpressionKind::Constant(constant);
    }
    expression
}

/// Creates an integer or `bool` constant from the low bits of a value.
#[allow(
    clippy::cast_possible_truncation,
    reason = "discarding bits is the point"
)]
const fn from_bits(ty: Type, value: i64) -> Option<Constant> {
    Some(match ty {
        Type::Bool => Constant::Bool(value & 1 != 0),
        Type::I8 => Constant::I8(value as i8),
        Type::I16 => Constant::I16(value as i16),
        Type::I32 => Constant::I32(value as i32),
        Type::I64 => Constant::I64(value),
        _ => return None,
    })
}

/// Rust's conversions round and saturate exactly like Java's.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    reason = "Java defines these conversions the same way"
)]
fn convert(op: ConvertOp, value: Constant, ty: Type) -> Option<Constant> {
    match (op, value, ty) {
        (ConvertOp::SExt | ConvertOp::Trunc, _, _) => from_bits(ty, integer(value)?),
        (ConvertOp::ZExt, Constant::I8(value), _) => from_bits(ty, value.cast_unsigned().into()),
        (ConvertOp::ZExt, Constant::I16(value), _) => from_bits(ty, value.cast_unsigned().into()),
        (ConvertOp::SiToFp, _, Type::F32) => Some(Constant::F32(integer(value)? as f32)),
        (ConvertOp::SiToFp, _, Type::F64) => Some(Constant::F64(integer(value)? as f64)),
        (ConvertOp::FpToSi, Constant::F32(value), Type::I32) => Some(Constant::I32(value as i32)),
        (ConvertOp::FpToSi, Constant::F32(value), Type::I64) => Some(Constant::I64(value as i64)),
        (ConvertOp::FpToSi, Constant::F64(value), Type::I32) => Some(Constant::I32(value as i32)),
        (ConvertOp::FpToSi, Constant::F64(value), Type::I64) => Some(Constant::I64(value as i64)),
        (ConvertOp::FpExt, Constant::F32(value), _) => Some(Constant::F64(value.into())),
        (ConvertOp::FpTrunc, Constant::F64(value), _) => Some(Constant::F32(value as f32)),
        _ => None,
    }
}

fn binary(op: BinaryOp, lhs: Constant, rhs: Constant) -> Option<Constant> {
    match (lhs, rhs) {
        (Constant::F32(lhs), Constant::F32(rhs)) => Some(Constant::F32(match op {
            BinaryOp::FAdd => lhs + rhs,
            BinaryOp::FSub => lhs - rhs,
            BinaryOp::FMul => lhs * rhs,
            BinaryOp::FDiv => lhs / rhs,
            BinaryOp::FRem => lhs % rhs,
            _ => return None,
        })),
        (Constant::F64(lhs), Constant::F64(rhs)) => Some(Constant::F64(match op {
            BinaryOp::FAdd => lhs + rhs,
            BinaryOp::FSub => lhs - rhs,
            BinaryOp::FMul => lhs * rhs,
            BinaryOp::FDiv => lhs / rhs,
            BinaryOp::FRem => lhs % rhs,
            _ => return None,
        })),
        _ => from_bits(
            lhs.ty(),
            binary_int(op, lhs.ty(), integer(lhs)?, integer(rhs)?)?,
        ),
    }
}

/// Computes with 64 bits. The caller keeps the low bits, which are right for
/// narrower types too, given sign-extended operands.
fn binary_int(op: BinaryOp, ty: Type, lhs: i64, rhs: i64) -> Option<i64> {
    let bits = if ty == Type::I64 { 64 } else { 32 };
    let distance = u32::try_from(rhs & (bits - 1)).ok()?;
    Some(match op {
        BinaryOp::Add => lhs.wrapping_add(rhs),
        BinaryOp::Sub => lhs.wrapping_sub(rhs),
        BinaryOp::Mul => lhs.wrapping_mul(rhs),
        // A division by zero is not a constant expression.
        BinaryOp::SDiv if rhs != 0 => lhs.wrapping_div(rhs),
        BinaryOp::SRem if rhs != 0 => lhs.wrapping_rem(rhs),
        BinaryOp::And => lhs & rhs,
        BinaryOp::Or => lhs | rhs,
        BinaryOp::Xor => lhs ^ rhs,
        BinaryOp::Shl => lhs.wrapping_shl(distance),
        BinaryOp::AShr => lhs.wrapping_shr(distance),
        BinaryOp::LShr if bits == 64 => (lhs.cast_unsigned() >> distance).cast_signed(),
        BinaryOp::LShr => (lhs & 0xffff_ffff) >> distance,
        _ => return None,
    })
}

fn compare_int(predicate: IntPredicate, lhs: Constant, rhs: Constant) -> Option<Constant> {
    let (lhs, rhs) = (integer(lhs)?, integer(rhs)?);
    Some(Constant::Bool(match predicate {
        IntPredicate::Eq => lhs == rhs,
        IntPredicate::Ne => lhs != rhs,
        IntPredicate::Slt => lhs < rhs,
        IntPredicate::Sle => lhs <= rhs,
        IntPredicate::Sgt => lhs > rhs,
        IntPredicate::Sge => lhs >= rhs,
        _ => return None,
    }))
}

#[allow(clippy::float_cmp, reason = "implements Java's comparison operators")]
fn compare_float(predicate: FloatPredicate, lhs: Constant, rhs: Constant) -> Option<Constant> {
    // Widening keeps the order.
    let (lhs, rhs) = match (lhs, rhs) {
        (Constant::F32(lhs), Constant::F32(rhs)) => (f64::from(lhs), f64::from(rhs)),
        (Constant::F64(lhs), Constant::F64(rhs)) => (lhs, rhs),
        _ => return None,
    };
    Some(Constant::Bool(match predicate {
        FloatPredicate::Eq => lhs == rhs,
        FloatPredicate::Ne => lhs != rhs,
        FloatPredicate::Lt => lhs < rhs,
        FloatPredicate::Le => lhs <= rhs,
        FloatPredicate::Gt => lhs > rhs,
        FloatPredicate::Ge => lhs >= rhs,
    }))
}
