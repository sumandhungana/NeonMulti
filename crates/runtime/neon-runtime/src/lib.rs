//! The NeonMulti runtime, linked statically into every compiled program.
//!
//! Compiled code calls the functions in this crate through the C ABI, as
//! described by `neon_abi::runtime`. Semantics specific to one source language
//! live in a module named after it.
//!
//! Output errors are ignored: a program whose output nobody reads keeps running.

#![allow(
    unsafe_code,
    reason = "exporting symbols and reading memory passed by compiled code"
)]

pub mod java;
pub mod math;

use neon_platform::{LINE_SEPARATOR, exit, flush_stdout, write_stderr, write_stdout};

/// Prints text to standard output.
pub(crate) fn print(text: &str) {
    let _ = write_stdout(text.as_bytes());
}

/// Views memory described by compiled code.
///
/// # Safety
///
/// `address` must point to `length` initialized bytes that stay unchanged for
/// the duration of `'a`, unless `length` is not positive.
unsafe fn bytes<'a>(address: *const u8, length: i64) -> &'a [u8] {
    match usize::try_from(length) {
        Ok(length) if length > 0 => {
            // SAFETY: guaranteed by the caller.
            unsafe { std::slice::from_raw_parts(address, length) }
        }
        _ => &[],
    }
}

/// Implements `neon_abi::runtime::FLUSH`.
#[unsafe(no_mangle)]
pub extern "C" fn neon_flush() {
    let _ = flush_stdout();
}

/// Implements `neon_abi::runtime::FAIL`.
///
/// # Safety
///
/// `message` must point to `length` initialized bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn neon_fail(message: *const u8, length: i64) {
    let _ = flush_stdout();
    // SAFETY: guaranteed by the caller.
    let mut output = unsafe { bytes(message, length) }.to_vec();
    output.extend_from_slice(LINE_SEPARATOR.as_bytes());
    let _ = write_stderr(&output);
    exit(1)
}

/// Implements `neon_abi::runtime::PRINT_TEXT`.
///
/// # Safety
///
/// `text` must point to `length` initialized bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn neon_print_text(text: *const u8, length: i64) {
    // SAFETY: guaranteed by the caller.
    let _ = write_stdout(unsafe { bytes(text, length) });
}

/// Implements `neon_abi::runtime::PRINT_LINE`.
#[unsafe(no_mangle)]
pub extern "C" fn neon_print_line() {
    print(LINE_SEPARATOR);
}

/// Implements `neon_abi::runtime::PRINT_I64`.
#[unsafe(no_mangle)]
pub extern "C" fn neon_print_i64(value: i64) {
    print(&value.to_string());
}

/// Implements `neon_abi::runtime::PRINT_BOOL`.
#[unsafe(no_mangle)]
pub extern "C" fn neon_print_bool(value: i32) {
    print(if value != 0 { "true" } else { "false" });
}

/// Implements `neon_abi::runtime::PRINT_UTF16`.
#[unsafe(no_mangle)]
pub extern "C" fn neon_print_utf16(unit: i32) {
    let character = u32::try_from(unit).ok().and_then(char::from_u32);
    print(character.unwrap_or('?').encode_utf8(&mut [0; 4]));
}

#[cfg(test)]
mod tests {
    use super::*;
    use neon_abi::AbiType::{F32, F64, I32, I64, Ptr};
    use neon_abi::runtime;

    /// Fails to compile or run if an implementation differs from its description.
    #[test]
    fn implementations_match_the_abi() {
        let _: extern "C" fn() = neon_flush;
        let _: unsafe extern "C" fn(*const u8, i64) = neon_fail;
        let _: unsafe extern "C" fn(*const u8, i64) = neon_print_text;
        let _: extern "C" fn() = neon_print_line;
        let _: extern "C" fn(i64) = neon_print_i64;
        let _: extern "C" fn(i32) = neon_print_bool;
        let _: extern "C" fn(i32) = neon_print_utf16;
        let _: extern "C" fn(f32) = java::neon_java_print_f32;
        let _: extern "C" fn(f64) = java::neon_java_print_f64;
        let _: [extern "C" fn(f64) -> f64; 14] = [
            math::neon_math_sqrt,
            math::neon_math_floor,
            math::neon_math_ceil,
            math::neon_math_rint,
            math::neon_math_sin,
            math::neon_math_cos,
            math::neon_math_tan,
            math::neon_math_asin,
            math::neon_math_acos,
            math::neon_math_atan,
            math::neon_math_exp,
            math::neon_math_log,
            math::neon_math_log10,
            math::neon_math_cbrt,
        ];
        let _: [extern "C" fn(f64, f64) -> f64; 2] = [math::neon_math_atan2, java::neon_java_pow];

        let described: Vec<_> = runtime::ALL
            .iter()
            .map(|function| (function.symbol, function.parameters, function.result))
            .collect();
        assert_eq!(
            described,
            [
                ("neon_flush", &[][..], None),
                ("neon_fail", &[Ptr, I64], None),
                ("neon_print_text", &[Ptr, I64], None),
                ("neon_print_line", &[], None),
                ("neon_print_i64", &[I64], None),
                ("neon_print_bool", &[I32], None),
                ("neon_print_utf16", &[I32], None),
                ("neon_java_print_f32", &[F32], None),
                ("neon_java_print_f64", &[F64], None),
                ("neon_math_sqrt", &[F64], Some(F64)),
                ("neon_math_floor", &[F64], Some(F64)),
                ("neon_math_ceil", &[F64], Some(F64)),
                ("neon_math_rint", &[F64], Some(F64)),
                ("neon_math_sin", &[F64], Some(F64)),
                ("neon_math_cos", &[F64], Some(F64)),
                ("neon_math_tan", &[F64], Some(F64)),
                ("neon_math_asin", &[F64], Some(F64)),
                ("neon_math_acos", &[F64], Some(F64)),
                ("neon_math_atan", &[F64], Some(F64)),
                ("neon_math_exp", &[F64], Some(F64)),
                ("neon_math_log", &[F64], Some(F64)),
                ("neon_math_log10", &[F64], Some(F64)),
                ("neon_math_cbrt", &[F64], Some(F64)),
                ("neon_math_atan2", &[F64, F64], Some(F64)),
                ("neon_java_pow", &[F64, F64], Some(F64)),
            ]
        );
    }
}
