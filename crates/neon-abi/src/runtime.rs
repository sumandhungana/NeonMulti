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
];

/// Finds a runtime function by symbol name.
#[must_use]
pub fn find(symbol: &str) -> Option<&'static RuntimeFunction> {
    ALL.iter().find(|function| function.symbol == symbol)
}
