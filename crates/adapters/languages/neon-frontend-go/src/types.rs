//! Types and constant values.

use std::fmt;

use neon_nir::{Constant, ConvertOp, Type};

use crate::number::Number;

/// A type of Go. `byte` and `rune` are other names for `uint8` and `int32`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GoType {
    Bool,
    /// Only for constants so far.
    String,
    Int,
    Int8,
    Int16,
    Int32,
    Int64,
    Uint,
    Uint8,
    Uint16,
    Uint32,
    Uint64,
    Uintptr,
    Float32,
    Float64,
    // The types of numeric constants that have no type of their own yet. Operations on two of
    // them have the type that comes last.
    UntypedInt,
    UntypedRune,
    UntypedFloat,
}

/// Why a type cannot represent a number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Unrepresentable {
    Overflow,
    Truncated,
}

impl GoType {
    /// Finds a type by its predeclared name.
    pub(crate) fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "bool" => Self::Bool,
            "string" => Self::String,
            "int" => Self::Int,
            "int8" => Self::Int8,
            "int16" => Self::Int16,
            "int32" | "rune" => Self::Int32,
            "int64" => Self::Int64,
            "uint" => Self::Uint,
            "uint8" | "byte" => Self::Uint8,
            "uint16" => Self::Uint16,
            "uint32" => Self::Uint32,
            "uint64" => Self::Uint64,
            "uintptr" => Self::Uintptr,
            "float32" => Self::Float32,
            "float64" => Self::Float64,
            _ => return None,
        })
    }

    pub(crate) fn is_untyped(self) -> bool {
        matches!(
            self,
            Self::UntypedInt | Self::UntypedRune | Self::UntypedFloat
        )
    }

    pub(crate) fn is_float(self) -> bool {
        matches!(self, Self::Float32 | Self::Float64 | Self::UntypedFloat)
    }

    pub(crate) fn is_integer(self) -> bool {
        self.is_numeric() && !self.is_float()
    }

    pub(crate) fn is_numeric(self) -> bool {
        !matches!(self, Self::Bool | Self::String)
    }

    pub(crate) fn is_unsigned(self) -> bool {
        matches!(
            self,
            Self::Uint | Self::Uint8 | Self::Uint16 | Self::Uint32 | Self::Uint64 | Self::Uintptr
        )
    }

    /// The type that a variable gets from a value of this type.
    pub(crate) fn default(self) -> Self {
        match self {
            Self::UntypedInt => Self::Int,
            Self::UntypedRune => Self::Int32,
            Self::UntypedFloat => Self::Float64,
            _ => self,
        }
    }

    /// The type of an operation on this and another type, both of them untyped.
    pub(crate) fn wider(self, other: Self) -> Self {
        let rank = |ty| match ty {
            Self::UntypedInt => 0,
            Self::UntypedRune => 1,
            _ => 2,
        };
        if rank(self) < rank(other) {
            other
        } else {
            self
        }
    }

    /// The type of values in NIR. Constants without a type have that of their default type.
    pub(crate) fn nir(self) -> Type {
        match self {
            Self::Bool => Type::Bool,
            Self::String => Type::Ptr,
            Self::Int8 | Self::Uint8 => Type::I8,
            Self::Int16 | Self::Uint16 => Type::I16,
            Self::Int32 | Self::Uint32 | Self::UntypedRune => Type::I32,
            Self::Int
            | Self::Int64
            | Self::Uint
            | Self::Uint64
            | Self::Uintptr
            | Self::UntypedInt => Type::I64,
            Self::Float32 => Type::F32,
            Self::Float64 | Self::UntypedFloat => Type::F64,
        }
    }

    /// The number of bits of an integer type, or 0.
    pub(crate) fn bits(self) -> u32 {
        self.nir().integer_bits().unwrap_or(0)
    }

    /// Converts a number to the nearest value of a numeric type, which must be exact for
    /// integers.
    pub(crate) fn represent(self, number: &Number) -> Result<Number, Unrepresentable> {
        let nearest = match self {
            Self::UntypedFloat => return Ok(number.clone()),
            Self::Float32 => number.to_f32().map(f64::from),
            Self::Float64 => number.to_f64(),
            _ if !number.is_integer() => return Err(Unrepresentable::Truncated),
            Self::UntypedInt | Self::UntypedRune => return Ok(number.clone()),
            _ => {
                let bits = self.bits() as usize;
                let fits = if self.is_unsigned() {
                    !number.is_negative() && number.bits() <= bits
                } else if number.is_negative() {
                    // The lowest number needs one bit more than its complement.
                    number
                        .combine(crate::number::BitOp::Xor, &(-1).into())
                        .bits()
                        < bits
                } else {
                    number.bits() < bits
                };
                return if fits {
                    Ok(number.clone())
                } else {
                    Err(Unrepresentable::Overflow)
                };
            }
        };
        nearest
            .map(Number::from_f64)
            .ok_or(Unrepresentable::Overflow)
    }

    /// Creates a constant for a number that the type can represent.
    pub(crate) fn constant(self, number: &Number) -> Constant {
        let bits = if self.is_integer() {
            number.low_bits()
        } else {
            0
        };
        match self.nir() {
            Type::I8 => Constant::I8(bits as i8),
            Type::I16 => Constant::I16(bits as i16),
            Type::I32 => Constant::I32(bits as i32),
            Type::F32 => Constant::F32(number.to_f32().unwrap_or(f32::INFINITY)),
            Type::F64 => Constant::F64(number.to_f64().unwrap_or(f64::INFINITY)),
            _ => Constant::I64(bits),
        }
    }

    /// The operation that converts to another numeric type, or `None` if the values stay as
    /// they are.
    pub(crate) fn conversion_to(self, to: Self) -> Option<ConvertOp> {
        let is_unsigned = self.is_unsigned();
        match (self.is_float(), to.is_float()) {
            (false, false) => match self.bits().cmp(&to.bits()) {
                std::cmp::Ordering::Less if is_unsigned => Some(ConvertOp::ZExt),
                std::cmp::Ordering::Less => Some(ConvertOp::SExt),
                std::cmp::Ordering::Equal => None,
                std::cmp::Ordering::Greater => Some(ConvertOp::Trunc),
            },
            (false, true) if is_unsigned => Some(ConvertOp::UiToFp),
            (false, true) => Some(ConvertOp::SiToFp),
            (true, false) if to.is_unsigned() => Some(ConvertOp::FpToUi),
            (true, false) => Some(ConvertOp::FpToSi),
            (true, true) => match (self.nir(), to.nir()) {
                (Type::F32, Type::F64) => Some(ConvertOp::FpExt),
                (Type::F64, Type::F32) => Some(ConvertOp::FpTrunc),
                _ => None,
            },
        }
    }
}

impl fmt::Display for GoType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Bool => "bool",
            Self::String => "string",
            Self::Int => "int",
            Self::Int8 => "int8",
            Self::Int16 => "int16",
            Self::Int32 => "int32",
            Self::Int64 => "int64",
            Self::Uint => "uint",
            Self::Uint8 => "uint8",
            Self::Uint16 => "uint16",
            Self::Uint32 => "uint32",
            Self::Uint64 => "uint64",
            Self::Uintptr => "uintptr",
            Self::Float32 => "float32",
            Self::Float64 => "float64",
            Self::UntypedInt => "untyped int",
            Self::UntypedRune => "untyped rune",
            Self::UntypedFloat => "untyped float",
        })
    }
}

/// The value of a constant.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum Value {
    Bool(bool),
    Number(Number),
    /// The bytes of a string, which need not be valid UTF-8.
    Text(Vec<u8>),
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Bool(value) => value.fmt(f),
            Self::Number(value) => value.fmt(f),
            Self::Text(value) => write!(f, "{:?}", String::from_utf8_lossy(value)),
        }
    }
}
