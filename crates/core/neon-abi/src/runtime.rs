//! The functions that the NeonMulti runtime provides to compiled code.
//!
//! `neon-runtime` implements them with the C calling convention. Compiler crates
//! use these descriptions to declare and check calls.

use crate::AbiType::{self, F32, F64, I32, I64, Ptr};

/// The interface of a runtime function.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuntimeFunction {
    /// The symbol name.
    pub symbol: &'static str,
    /// The parameter types.
    pub parameters: &'static [AbiType],
    /// The result type, or `None` if the function returns nothing.
    pub result: Option<AbiType>,
}

const fn procedure(symbol: &'static str, parameters: &'static [AbiType]) -> RuntimeFunction {
    RuntimeFunction {
        symbol,
        parameters,
        result: None,
    }
}

/// Writes any buffered output. Every program calls this before it ends.
pub const FLUSH: RuntimeFunction = procedure("neon_flush", &[]);

/// Writes a message (address, length) and a line break to standard error, then
/// ends the process with exit code 1. Does not return.
pub const FAIL: RuntimeFunction = procedure("neon_fail", &[Ptr, I64]);

/// Prints UTF-8 text (address, length).
pub const PRINT_TEXT: RuntimeFunction = procedure("neon_print_text", &[Ptr, I64]);

/// Prints the platform's line separator.
pub const PRINT_LINE: RuntimeFunction = procedure("neon_print_line", &[]);

/// Prints a signed integer in decimal.
pub const PRINT_I64: RuntimeFunction = procedure("neon_print_i64", &[I64]);

/// Prints `true` or `false`; any value but 0 is true.
pub const PRINT_BOOL: RuntimeFunction = procedure("neon_print_bool", &[I32]);

/// Prints the character for one UTF-16 code unit, or `?` for a lone surrogate.
pub const PRINT_UTF16: RuntimeFunction = procedure("neon_print_utf16", &[I32]);

/// Prints a `float` the way Java's `Float.toString` formats it.
pub const JAVA_PRINT_F32: RuntimeFunction = procedure("neon_java_print_f32", &[F32]);

/// Prints a `double` the way Java's `Double.toString` formats it.
pub const JAVA_PRINT_F64: RuntimeFunction = procedure("neon_java_print_f64", &[F64]);

const fn math(symbol: &'static str, parameters: &'static [AbiType]) -> RuntimeFunction {
    RuntimeFunction {
        symbol,
        parameters,
        result: Some(F64),
    }
}

/// Computes the square root.
pub const MATH_SQRT: RuntimeFunction = math("neon_math_sqrt", &[F64]);

/// Computes the largest integer that is not greater.
pub const MATH_FLOOR: RuntimeFunction = math("neon_math_floor", &[F64]);

/// Computes the smallest integer that is not less.
pub const MATH_CEIL: RuntimeFunction = math("neon_math_ceil", &[F64]);

/// Computes the nearest integer, ties to even.
pub const MATH_RINT: RuntimeFunction = math("neon_math_rint", &[F64]);

/// Computes the sine.
pub const MATH_SIN: RuntimeFunction = math("neon_math_sin", &[F64]);

/// Computes the cosine.
pub const MATH_COS: RuntimeFunction = math("neon_math_cos", &[F64]);

/// Computes the tangent.
pub const MATH_TAN: RuntimeFunction = math("neon_math_tan", &[F64]);

/// Computes the arc sine.
pub const MATH_ASIN: RuntimeFunction = math("neon_math_asin", &[F64]);

/// Computes the arc cosine.
pub const MATH_ACOS: RuntimeFunction = math("neon_math_acos", &[F64]);

/// Computes the arc tangent.
pub const MATH_ATAN: RuntimeFunction = math("neon_math_atan", &[F64]);

/// Computes e raised to a number.
pub const MATH_EXP: RuntimeFunction = math("neon_math_exp", &[F64]);

/// Computes the natural logarithm.
pub const MATH_LOG: RuntimeFunction = math("neon_math_log", &[F64]);

/// Computes the logarithm to base 10.
pub const MATH_LOG10: RuntimeFunction = math("neon_math_log10", &[F64]);

/// Computes the cube root.
pub const MATH_CBRT: RuntimeFunction = math("neon_math_cbrt", &[F64]);

/// Computes the angle of a point given as y and x.
pub const MATH_ATAN2: RuntimeFunction = math("neon_math_atan2", &[F64, F64]);

/// Raises a number to a power, with Java's rules for NaN and infinity.
pub const JAVA_POW: RuntimeFunction = math("neon_java_pow", &[F64, F64]);

/// Every runtime function.
pub const ALL: &[RuntimeFunction] = &[
    FLUSH,
    FAIL,
    PRINT_TEXT,
    PRINT_LINE,
    PRINT_I64,
    PRINT_BOOL,
    PRINT_UTF16,
    JAVA_PRINT_F32,
    JAVA_PRINT_F64,
    MATH_SQRT,
    MATH_FLOOR,
    MATH_CEIL,
    MATH_RINT,
    MATH_SIN,
    MATH_COS,
    MATH_TAN,
    MATH_ASIN,
    MATH_ACOS,
    MATH_ATAN,
    MATH_EXP,
    MATH_LOG,
    MATH_LOG10,
    MATH_CBRT,
    MATH_ATAN2,
    JAVA_POW,
];

/// Finds a runtime function by symbol name.
#[must_use]
pub fn find(symbol: &str) -> Option<&'static RuntimeFunction> {
    ALL.iter().find(|function| function.symbol == symbol)
}
