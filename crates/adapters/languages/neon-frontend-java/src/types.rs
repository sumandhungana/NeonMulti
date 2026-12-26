//! Java's primitive types and the conversions between them.

use std::fmt;

use neon_nir::{Constant, ConvertOp, Type};

/// A primitive type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum JavaType {
    Boolean,
    Byte,
    Short,
    Char,
    Int,
    Long,
    Float,
    Double,
}

impl fmt::Display for JavaType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Boolean => "boolean",
            Self::Byte => "byte",
            Self::Short => "short",
            Self::Char => "char",

            Self::Int => "int",
            Self::Long => "long",
            Self::Float => "float",
            Self::Double => "double",
        })
    }
}

impl JavaType {
    pub(crate) fn from_keyword(word: &str) -> Option<Self> {
        Some(match word {
            "boolean" => Self::Boolean,
            "byte" => Self::Byte,
            "short" => Self::Short,
            "char" => Self::Char,
            "int" => Self::Int,
            "long" => Self::Long,
            "float" => Self::Float,
            "double" => Self::Double,
            _ => return None,
        })
    }

    pub(crate) const fn nir(self) -> Type {
        match self {
            Self::Boolean => Type::Bool,
            Self::Byte => Type::I8,
            Self::Short | Self::Char => Type::I16,
            Self::Int => Type::I32,
            Self::Long => Type::I64,
            Self::Float => Type::F32,
            Self::Double => Type::F64,
        }
    }

    /// The value that fields have until they are assigned.
    pub(crate) const fn zero(self) -> Constant {
        match self {
            Self::Boolean => Constant::Bool(false),
            Self::Byte => Constant::I8(0),
            Self::Short | Self::Char => Constant::I16(0),
            Self::Int => Constant::I32(0),
            Self::Long => Constant::I64(0),
            Self::Float => Constant::F32(0.0),
            Self::Double => Constant::F64(0.0),
        }
    }

    pub(crate) const fn is_numeric(self) -> bool {
        !matches!(self, Self::Boolean)
    }

    pub(crate) const fn is_floating(self) -> bool {
        matches!(self, Self::Float | Self::Double)
    }

    pub(crate) const fn is_integral(self) -> bool {
        self.is_numeric() && !self.is_floating()
    }

    /// Whether a value converts implicitly, by identity or widening.
    pub(crate) fn widens_to(self, to: Self) -> bool {
        use JavaType::{Boolean, Byte, Char, Double, Float, Int, Long, Short};
        self == to
            || match self {
                Boolean | Double => false,
                Byte => matches!(to, Short | Int | Long | Float | Double),
                Short | Char => matches!(to, Int | Long | Float | Double),
                Int => matches!(to, Long | Float | Double),
                Long => matches!(to, Float | Double),
                Float => to == Double,
            }
    }

    /// The type that arithmetic on a single operand of this type is done in.
    pub(crate) const fn promoted(self) -> Self {
        match self {
            Self::Byte | Self::Short | Self::Char => Self::Int,
            other => other,
        }
    }

    /// The type that arithmetic on two numeric operands is done in.
    pub(crate) fn promoted_with(self, other: Self) -> Self {
        [Self::Double, Self::Float, Self::Long]
            .into_iter()
            .find(|&ty| self == ty || other == ty)
            .unwrap_or(Self::Int)
    }

    /// The range of values, for the types that constants narrow to implicitly.
    pub(crate) const fn small_range(self) -> Option<(i64, i64)> {
        match self {
            Self::Byte => Some((-0x80, 0x7f)),
            Self::Short => Some((-0x8000, 0x7fff)),
            Self::Char => Some((0, 0xffff)),
            _ => None,
        }
    }

    /// The operations that convert a numeric value, with the type after each.
    pub(crate) fn conversion_to(self, to: Self) -> Vec<(ConvertOp, Type)> {
        let (from, target) = (self.nir(), to.nir());
        match (self.is_floating(), to.is_floating()) {
            (false, false) => match from.integer_bits().cmp(&target.integer_bits()) {
                // Includes `short` to `char` and back, which keep their bits.
                std::cmp::Ordering::Equal => Vec::new(),
                std::cmp::Ordering::Greater => vec![(ConvertOp::Trunc, target)],
                std::cmp::Ordering::Less if self == Self::Char => vec![(ConvertOp::ZExt, target)],
                std::cmp::Ordering::Less => vec![(ConvertOp::SExt, target)],
            },
            (false, true) => {
                let mut steps = self.conversion_to(self.promoted());
                steps.push((ConvertOp::SiToFp, target));
                steps
            }
            // Types narrower than `int` are reached through `int`.
            (true, false) if to == Self::Long => vec![(ConvertOp::FpToSi, target)],
            (true, false) => {
                let mut steps = vec![(ConvertOp::FpToSi, Type::I32)];
                steps.extend(Self::Int.conversion_to(to));
                steps
            }
            (true, true) => match (self, to) {
                (Self::Float, Self::Double) => vec![(ConvertOp::FpExt, target)],
                (Self::Double, Self::Float) => vec![(ConvertOp::FpTrunc, target)],
                _ => Vec::new(),
            },
        }
    }
}
