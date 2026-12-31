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

pub mod array;
pub mod go;
pub mod goroutine;
pub mod java;
pub mod math;
pub mod thread;

use std::sync::atomic::{AtomicPtr, AtomicU32, Ordering};

use array::Reference;
use neon_gc::HeapType;
use neon_platform::{LINE_SEPARATOR, exit, flush_stdout, write_stderr, write_stdout};

/// The first half of a character that was printed as UTF-16, or 0. The second half
/// can come in a later call.
static PENDING: AtomicU32 = AtomicU32::new(0);

/// Prints text to standard output.
pub(crate) fn print(text: &str) {
    print_bytes(text.as_bytes());
}

/// Writes bytes to standard output as they are.
fn print_bytes(bytes: &[u8]) {
    finish_character();
    let _ = write_stdout(bytes);
}

/// Prints UTF-16 text, with `?` for halves of characters that remain alone.
pub(crate) fn print_utf16(units: &[u16]) {
    let pending = u16::try_from(PENDING.swap(0, Ordering::Relaxed)).unwrap_or(0);
    let units = (pending != 0)
        .then_some(pending)
        .into_iter()
        .chain(units.iter().copied());
    let mut text = String::new();
    let mut rest = char::decode_utf16(units).peekable();
    while let Some(character) = rest.next() {
        match character {
            Ok(character) => text.push(character),
            Err(error) if rest.peek().is_none() && error.unpaired_surrogate() < 0xdc00 => {
                PENDING.store(error.unpaired_surrogate().into(), Ordering::Relaxed);
            }
            Err(_) => text.push('?'),
        }
    }
    let _ = write_stdout(text.as_bytes());
}

/// Prints `?` if the second half of a character never came.
fn finish_character() {
    if PENDING.swap(0, Ordering::Relaxed) != 0 {
        let _ = write_stdout(b"?");
    }
}

/// Ends the program with an error message.
pub(crate) fn fail(message: &str) -> ! {
    print_error(&format!("{message}{LINE_SEPARATOR}"));
    exit(1)
}

/// Prints text to standard error, after everything printed so far.
pub(crate) fn print_error(text: &str) {
    finish_character();
    let _ = flush_stdout();
    let _ = write_stderr(text.as_bytes());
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

/// An environment variable that limits the memory for managed objects, in megabytes.
const MAXIMUM: &str = "NEON_MAX_HEAP_MB";

// Environment variables for tests of the garbage collector. Their value is a number of
// allocations.

/// Overwrites objects that could be freed instead of freeing them, at every so many.
const CHECK: &str = "NEON_GC_CHECK";

/// Collects garbage at every so many, even if there is enough memory.
const INTERVAL: &str = "NEON_GC_INTERVAL";

/// Lets this number decide when threads take turns, always in the same way.
const TURNS: &str = "NEON_TURNS";

/// Implements `neon_abi::runtime::START`.
///
/// # Safety
///
/// `types` must point to that many descriptions of heap types, and `globals` to that many
/// addresses of variables with references. Neither may ever change. `thread_entry` must be a
/// function of compiled code.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn neon_start(
    types: *const HeapType,
    type_count: i64,
    globals: *const *const AtomicPtr<u8>,
    global_count: i64,
    thread_entry: Option<extern "C" fn()>,
) {
    let count = |count: i64| usize::try_from(count).unwrap_or(0);
    thread::set_entry(thread_entry);
    // SAFETY: guaranteed by the caller. Compiled code calls this first.
    unsafe { neon_gc::start(types, count(type_count), globals, count(global_count)) };
    let number = |name| std::env::var(name).ok()?.parse::<u64>().ok();
    if let Some(megabytes) = number(MAXIMUM) {
        let bytes = megabytes.saturating_mul(1 << 20);
        neon_gc::set_maximum(usize::try_from(bytes).unwrap_or(usize::MAX));
    }
    if let Some(seed) = number(TURNS) {
        neon_scheduler::decide_turns(seed);
    }
    if let Some(interval) = number(CHECK) {
        neon_gc::check::turn_on(interval);
    } else if let Some(interval) = number(INTERVAL) {
        neon_gc::collect_at_every(interval);
    }
}

/// Implements `neon_abi::runtime::OVERFLOW`.
#[unsafe(no_mangle)]
pub extern "C" fn neon_overflow() {
    fail("stack overflow");
}

/// Implements `neon_abi::runtime::FLUSH`.
#[unsafe(no_mangle)]
pub extern "C" fn neon_flush() {
    finish_character();
    let _ = flush_stdout();
}

/// Implements `neon_abi::runtime::FAIL`.
///
/// # Safety
///
/// `message` must point to `length` initialized bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn neon_fail(message: *const u8, length: i64) {
    // SAFETY: guaranteed by the caller.
    fail(&String::from_utf8_lossy(unsafe { bytes(message, length) }))
}

/// Implements `neon_abi::runtime::PRINT_TEXT`.
///
/// # Safety
///
/// `text` must point to `length` initialized bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn neon_print_text(text: *const u8, length: i64) {
    // SAFETY: guaranteed by the caller.
    print_bytes(unsafe { bytes(text, length) });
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

/// Implements `neon_abi::runtime::PRINT_U64`.
#[unsafe(no_mangle)]
pub extern "C" fn neon_print_u64(value: i64) {
    print(&value.cast_unsigned().to_string());
}

/// Implements `neon_abi::runtime::PRINT_BYTES`.
///
/// # Safety
///
/// `array` must be an array of bytes that has these, or null if `length` is 0.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn neon_print_bytes(array: Reference, start: i64, length: i64) {
    // SAFETY: guaranteed by the caller. Nothing changes the array in the meantime.
    print_bytes(unsafe { array::part(array, start, length) });
}

/// Implements `neon_abi::runtime::PRINT_BOOL`.
#[unsafe(no_mangle)]
pub extern "C" fn neon_print_bool(value: i32) {
    print(if value != 0 { "true" } else { "false" });
}

/// Implements `neon_abi::runtime::PRINT_UTF16`.
#[unsafe(no_mangle)]
pub extern "C" fn neon_print_utf16(unit: i32) {
    print_utf16(&[u16::try_from(unit).unwrap_or(0xfffd)]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use neon_abi::AbiType::{F32, F64, I32, I64, Ptr, Ref};
    use neon_abi::runtime;

    /// Fails to compile or run if an implementation differs from its description.
    #[test]
    fn implementations_match_the_abi() {
        let _: extern "C" fn() = neon_flush;
        let _: unsafe extern "C" fn(*const u8, i64) = neon_fail;
        let _: unsafe extern "C" fn(*const u8, i64) = neon_print_text;
        let _: extern "C" fn() = neon_print_line;
        let _: [extern "C" fn(i64); 2] = [neon_print_i64, neon_print_u64];
        let _: extern "C" fn(i32) = neon_print_bool;
        let _: extern "C" fn(i32) = neon_print_utf16;
        let _: extern "C" fn(f32) = java::neon_java_print_f32;
        let _: extern "C" fn(f64) = java::neon_java_print_f64;
        let _: extern "C" fn(f32) = go::neon_go_print_f32;
        let _: extern "C" fn(f64) = go::neon_go_print_f64;
        let _: unsafe extern "C" fn(*const u8, i64) = go::neon_go_panic;
        let _: extern "C" fn(i32, i64, i64, i32) = go::neon_go_bounds;
        let _: extern "C" fn(i64, i64, i64, i32) -> i64 = go::neon_go_grow;
        let _: extern "C" fn(Reference) -> i64 = go::neon_go_address;
        let _: unsafe extern "C" fn(Reference, i64, i64) = go::neon_go_fail;
        let _: unsafe extern "C" fn(f64, i32, i64, i64, Reference) -> i64 =
            go::neon_go_format_float;
        let _: extern "C" fn(i32) -> i32 = go::neon_go_is_printable;
        let _: unsafe extern "C" fn(Reference, i64, i64) -> i64 = go::neon_go_hash_bytes;
        let _: extern "C" fn(f64) -> i64 = go::neon_go_hash_float;
        let _: extern "C" fn() -> i64 = go::neon_go_random;
        let _: unsafe extern "C" fn(Reference) = goroutine::neon_go_start;
        let _: extern "C" fn() -> Reference = goroutine::neon_go_function;
        let _: [extern "C" fn(); 3] = [
            goroutine::neon_go_pause,
            goroutine::neon_go_yield,
            goroutine::neon_go_wait,
        ];
        let _: extern "C" fn(i64) = goroutine::neon_go_sleep;
        let _: extern "C" fn() -> i64 = goroutine::neon_go_current;
        let _: extern "C" fn(i64) = goroutine::neon_go_wake;
        let _: extern "C" fn(i64, i64, i64) = go::neon_go_check_make;
        let _: unsafe extern "C" fn(Reference, i64, i64) -> i64 = go::neon_go_decode;
        let _: unsafe extern "C" fn(Reference, i64, i64) = neon_print_bytes;
        let _: unsafe extern "C" fn(Reference, i64, Reference, i64, i64, i64) =
            array::neon_copy_elements;
        let _: unsafe extern "C" fn(Reference, i64, i64, Reference, i64, i64) -> i32 =
            array::neon_compare_bytes;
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

        let _: extern "C" fn(i64, i64, i64) -> Reference = array::neon_allocate_array;
        let _: unsafe extern "C" fn(
            *const HeapType,
            i64,
            *const *const AtomicPtr<u8>,
            i64,
            Option<extern "C" fn()>,
        ) = neon_start;
        let _: [extern "C" fn(); 2] = [thread::neon_thread_pause, thread::neon_thread_finish];
        let _: unsafe extern "C" fn(Reference, i32) -> i32 = thread::neon_thread_start;
        let _: extern "C" fn() -> Reference = thread::neon_thread_current;
        let _: extern "C" fn(i64) -> i32 = thread::neon_thread_sleep;
        let _: extern "C" fn(i32, i64) -> i32 = thread::neon_thread_join;
        let _: extern "C" fn(i32) = thread::neon_thread_interrupt;
        let _: extern "C" fn(i32, i32) -> i32 = thread::neon_thread_interrupted;
        let _: extern "C" fn(i32) -> i32 = thread::neon_thread_state;
        let _: extern "C" fn() -> i32 = thread::neon_pause_requested;
        let _: extern "C" fn(Reference) = thread::neon_monitor_enter;
        let _: [extern "C" fn(Reference) -> i32; 2] =
            [thread::neon_monitor_exit, thread::neon_monitor_held];
        let _: extern "C" fn(Reference, i64) -> i32 = thread::neon_monitor_wait;
        let _: extern "C" fn(Reference, i32) -> i32 = thread::neon_monitor_notify;
        let _: extern "C" fn(i32) = thread::neon_class_begin;
        let _: extern "C" fn(i32, i32) = thread::neon_class_end;
        let _: extern "C" fn(i32) -> i32 = thread::neon_class_wait;
        let _: extern "C" fn() = neon_overflow;
        let _: [unsafe extern "C" fn(Reference); 3] = [
            java::neon_java_print_string,
            java::neon_java_fail,
            java::neon_java_print_error,
        ];
        let _: [extern "C" fn() -> Reference; 2] =
            [java::neon_java_line_separator, java::neon_java_read_line];
        let _: [extern "C" fn() -> i64; 3] = [
            java::neon_java_millis,
            java::neon_java_nanos,
            java::neon_java_random,
        ];
        let _: extern "C" fn(i32) = java::neon_java_exit;
        let _: extern "C" fn(i32) -> i32 = java::neon_java_letter;
        let _: extern "C" fn() -> i32 = java::neon_java_processors;
        let _: extern "C" fn(i32) -> i64 = java::neon_java_memory;
        let _: extern "C" fn(i32) -> Reference = java::neon_java_arguments;
        let _: extern "C" fn(i32, i32) = java::neon_java_start;
        let _: extern "C" fn(i32, i32) -> i32 = java::neon_java_has_room;
        let _: extern "C" fn(Reference) -> i32 = java::neon_java_identity;
        let _: unsafe extern "C" fn(Reference, Reference) -> Reference = java::neon_java_join;
        let _: [unsafe extern "C" fn(Reference, i32, i32) -> Reference; 2] =
            [java::neon_java_slice, java::neon_java_from_part];
        let _: extern "C" fn(i64, i64) -> Option<std::ptr::NonNull<u8>> =
            array::neon_allocate_object;
        let _: [unsafe extern "C" fn(Reference) -> Reference; 4] = [
            java::neon_java_from_chars,
            java::neon_java_to_chars,
            java::neon_java_upper,
            java::neon_java_lower,
        ];
        let _: unsafe extern "C" fn(Reference, i32) -> Reference = java::neon_java_new_like;
        let _: extern "C" fn(i64) -> Reference = java::neon_java_text_i64;
        let _: extern "C" fn(f32) -> Reference = java::neon_java_text_f32;
        let _: extern "C" fn(f64) -> Reference = java::neon_java_text_f64;
        let _: unsafe extern "C" fn(Reference) -> i32 = java::neon_java_is_number;
        let _: unsafe extern "C" fn(Reference) -> f64 = java::neon_java_parse_f64;
        let _: unsafe extern "C" fn(Reference) -> f32 = java::neon_java_parse_f32;
        let _: extern "C" fn(f32) -> i32 = java::neon_java_bits_f32;
        let _: extern "C" fn(f64) -> i64 = java::neon_java_bits_f64;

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
                ("neon_print_u64", &[I64], None),
                ("neon_print_bytes", &[Ref, I64, I64], None),
                ("neon_copy_elements", &[Ref, I64, Ref, I64, I64, I64], None),
                (
                    "neon_compare_bytes",
                    &[Ref, I64, I64, Ref, I64, I64],
                    Some(I32)
                ),
                ("neon_print_bool", &[I32], None),
                ("neon_print_utf16", &[I32], None),
                ("neon_java_print_f32", &[F32], None),
                ("neon_java_print_f64", &[F64], None),
                ("neon_go_print_f32", &[F32], None),
                ("neon_go_print_f64", &[F64], None),
                ("neon_go_panic", &[Ptr, I64], None),
                ("neon_go_address", &[Ref], Some(I64)),
                ("neon_go_fail", &[Ref, I64, I64], None),
                (
                    "neon_go_format_float",
                    &[F64, I32, I64, I64, Ref],
                    Some(I64),
                ),
                ("neon_go_hash_bytes", &[Ref, I64, I64], Some(I64)),
                ("neon_go_hash_float", &[F64], Some(I64)),
                ("neon_go_random", &[], Some(I64)),
                ("neon_go_start", &[Ref], None),
                ("neon_go_function", &[], Some(Ref)),
                ("neon_go_pause", &[], None),
                ("neon_go_yield", &[], None),
                ("neon_go_sleep", &[I64], None),
                ("neon_go_current", &[], Some(I64)),
                ("neon_go_wake", &[I64], None),
                ("neon_go_wait", &[], None),
                ("neon_go_is_printable", &[I32], Some(I32)),
                ("neon_go_bounds", &[I32, I64, I64, I32], None),
                ("neon_go_grow", &[I64, I64, I64, I32], Some(I64)),
                ("neon_go_check_make", &[I64, I64, I64], None),
                ("neon_go_decode", &[Ref, I64, I64], Some(I64)),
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
                ("neon_java_print_string", &[Ref], None),
                ("neon_java_fail", &[Ref], None),
                ("neon_java_print_error", &[Ref], None),
                ("neon_java_line_separator", &[], Some(Ref)),
                ("neon_java_start", &[I32, I32], None),
                ("neon_java_identity", &[Ref], Some(I32)),
                ("neon_java_arguments", &[I32], Some(Ref)),
                ("neon_java_join", &[Ref, Ref], Some(Ref)),
                ("neon_java_new_like", &[Ref, I32], Some(Ref)),
                ("neon_java_has_room", &[I32, I32], Some(I32)),
                ("neon_java_slice", &[Ref, I32, I32], Some(Ref)),
                ("neon_java_from_chars", &[Ref], Some(Ref)),
                ("neon_java_from_part", &[Ref, I32, I32], Some(Ref)),
                ("neon_java_to_chars", &[Ref], Some(Ref)),
                ("neon_java_text_i64", &[I64], Some(Ref)),
                ("neon_java_text_f32", &[F32], Some(Ref)),
                ("neon_java_text_f64", &[F64], Some(Ref)),
                ("neon_java_is_number", &[Ref], Some(I32)),
                ("neon_java_parse_f64", &[Ref], Some(F64)),
                ("neon_java_parse_f32", &[Ref], Some(F32)),
                ("neon_java_bits_f32", &[F32], Some(I32)),
                ("neon_java_bits_f64", &[F64], Some(I64)),
                ("neon_java_upper", &[Ref], Some(Ref)),
                ("neon_java_lower", &[Ref], Some(Ref)),
                ("neon_java_read_line", &[], Some(Ref)),
                ("neon_java_millis", &[], Some(I64)),
                ("neon_java_nanos", &[], Some(I64)),
                ("neon_java_random", &[], Some(I64)),
                ("neon_java_exit", &[I32], None),
                ("neon_java_letter", &[I32], Some(I32)),
                ("neon_java_processors", &[], Some(I32)),
                ("neon_java_memory", &[I32], Some(I64)),
                ("neon_pause_requested", &[], Some(I32)),
                ("neon_thread_pause", &[], None),
                ("neon_thread_start", &[Ref, I32], Some(I32)),
                ("neon_thread_current", &[], Some(Ref)),
                ("neon_thread_sleep", &[I64], Some(I32)),
                ("neon_thread_join", &[I32, I64], Some(I32)),
                ("neon_thread_interrupt", &[I32], None),
                ("neon_thread_interrupted", &[I32, I32], Some(I32)),
                ("neon_thread_state", &[I32], Some(I32)),
                ("neon_thread_finish", &[], None),
                ("neon_monitor_enter", &[Ref], None),
                ("neon_monitor_exit", &[Ref], Some(I32)),
                ("neon_monitor_wait", &[Ref, I64], Some(I32)),
                ("neon_monitor_notify", &[Ref, I32], Some(I32)),
                ("neon_monitor_held", &[Ref], Some(I32)),
                ("neon_class_begin", &[I32], None),
                ("neon_class_end", &[I32, I32], None),
                ("neon_class_wait", &[I32], Some(I32)),
            ]
        );
    }
}
