//! What only Go programs need.

use std::fmt::LowerExp;
use std::hash::{BuildHasher, Hasher, RandomState};
use std::str::FromStr;
use std::sync::atomic::{AtomicU64, Ordering};

use neon_platform::exit;

use crate::array::{Reference, part};
use crate::{bytes, print, print_error};

/// Implements `neon_abi::runtime::GO_PRINT_F32`.
#[unsafe(no_mangle)]
pub extern "C" fn neon_go_print_f32(value: f32) {
    print(&format_float(value, value.into()));
}

/// Implements `neon_abi::runtime::GO_PRINT_F64`.
#[unsafe(no_mangle)]
pub extern "C" fn neon_go_print_f64(value: f64) {
    print(&format_float(value, value));
}

/// Implements `neon_abi::runtime::GO_ADDRESS`.
#[unsafe(no_mangle)]
pub extern "C" fn neon_go_address(object: Reference) -> i64 {
    // Objects do not move. Go's addresses begin with these digits as well.
    let address = object.map_or(0, |object| object.addr().get() as i64);
    if address == 0 {
        0
    } else {
        address & 0xf_ffff_ffff | 0xc0_0000_0000
    }
}

/// Implements `neon_abi::runtime::GO_FAIL`.
///
/// # Safety
///
/// `array` must be an array of bytes with these.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn neon_go_fail(array: Reference, start: i64, length: i64) {
    // SAFETY: guaranteed by the caller.
    let text = unsafe { part(array, start, length) };
    print_error(&String::from_utf8_lossy(text));
    exit(2)
}

/// Implements `neon_abi::runtime::GO_FORMAT_FLOAT`.
///
/// # Safety
///
/// `target` must be an array of bytes that is long enough, which nothing else uses.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn neon_go_format_float(
    value: f64,
    verb: i32,
    precision: i64,
    bits: i64,
    target: Reference,
) -> i64 {
    let verb = u32::try_from(verb).ok().and_then(char::from_u32);
    let text = format_with(value, verb.unwrap_or('g'), precision, bits);
    // SAFETY: guaranteed by the caller.
    unsafe { crate::array::write(target, text.as_bytes()) };
    text.len() as i64
}

/// Mixes a number into a hash.
fn mix(hash: u64, value: u64) -> u64 {
    let mixed = (hash ^ value).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    mixed ^ mixed >> 32
}

/// Implements `neon_abi::runtime::GO_HASH_BYTES`.
///
/// # Safety
///
/// `array` must be an array of bytes with these, or null if there are none.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn neon_go_hash_bytes(array: Reference, start: i64, length: i64) -> i64 {
    // SAFETY: guaranteed by the caller. Nothing changes the array in the meantime.
    let bytes = unsafe { part(array, start, length) };
    let (chunks, rest) = bytes.as_chunks::<8>();
    let mut hash = mix(7, bytes.len() as u64);
    for chunk in chunks {
        hash = mix(hash, u64::from_le_bytes(*chunk));
    }
    let last = rest
        .iter()
        .fold(0, |last, &byte| last << 8 | u64::from(byte));
    mix(hash, last).cast_signed()
}

/// Implements `neon_abi::runtime::GO_HASH_FLOAT`.
#[unsafe(no_mangle)]
pub extern "C" fn neon_go_hash_float(value: f64) -> i64 {
    // Both zeros are equal, while NaN is not even equal to itself.
    let bits = if value == 0.0 {
        0
    } else if value.is_nan() {
        neon_go_random().cast_unsigned()
    } else {
        value.to_bits()
    };
    mix(8, bits).cast_signed()
}

/// Implements `neon_abi::runtime::GO_RANDOM`.
#[unsafe(no_mangle)]
pub extern "C" fn neon_go_random() -> i64 {
    static STATE: AtomicU64 = AtomicU64::new(0);
    // Rust gives each of these other keys. Tests need the same numbers each time.
    let other = || RandomState::new().build_hasher().finish();
    let seed = || neon_scheduler::seed().unwrap_or_else(other) | 1;
    let old = STATE.load(Ordering::Relaxed);
    let next = mix(if old == 0 { seed() } else { old }, 0x5555);
    STATE.store(next | 1 << 63, Ordering::Relaxed);
    next.cast_signed()
}

/// Implements `neon_abi::runtime::GO_IS_PRINTABLE`.
#[unsafe(no_mangle)]
pub extern "C" fn neon_go_is_printable(character: i32) -> i32 {
    let character = u32::try_from(character).ok().and_then(char::from_u32);
    i32::from(character.is_some_and(is_printable))
}

fn is_printable(character: char) -> bool {
    match character {
        ' '..='~' => true,
        '\u{ad}' => false,
        // Rust escapes the same characters, except for some that combine with others.
        _ => character.escape_debug().count() == 1 || !character.is_control() && is_mark(character),
    }
}

/// Whether Rust only escapes a character because it combines with the one before it.
fn is_mark(character: char) -> bool {
    let after_another = ['a', character];
    let text: String = after_another.iter().collect();
    text.escape_debug().count() == 2
}

/// Formats a number like `strconv.FormatFloat` with the verbs `e`, `E`, `f`, `g` and `G`.
fn format_with(value: f64, verb: char, precision: i64, bits: i64) -> String {
    if value.is_nan() || value.is_infinite() {
        return format_float(value, value);
    }
    #[allow(clippy::cast_possible_truncation, reason = "the value is an f32")]
    let shortest = || {
        if bits == 32 {
            shortest(value as f32)
        } else {
            shortest(value)
        }
    };
    let precision = usize::try_from(precision).ok();
    let upper = |text: String, is_upper: bool| {
        if is_upper { text.to_uppercase() } else { text }
    };
    match verb {
        'e' | 'E' => {
            let text = precision.map_or_else(shortest, |precision| format!("{value:.precision$e}"));
            upper(with_exponent(&text), verb == 'E')
        }
        'f' => match precision {
            Some(precision) => format!("{value:.precision$}"),
            None => {
                let text = shortest();
                let (digits, exponent) = split_exponent(&text);
                plain(digits, exponent)
            }
        },
        _ => {
            let digits = precision.map(|precision| precision.max(1));
            let text = digits.map_or_else(shortest, |digits| format!("{value:.*e}", digits - 1));
            let (digits_text, exponent) = split_exponent(&text);
            // Zeros at the end do not matter.
            let digits_text = if digits_text.contains('.') {
                digits_text.trim_end_matches('0').trim_end_matches('.')
            } else {
                digits_text
            };
            let count = digits_text.bytes().filter(u8::is_ascii_digit).count();
            let mut limit = digits.unwrap_or(6);
            if limit > count && count as i64 > i64::from(exponent) {
                limit = count;
            }
            if digits.is_none() {
                limit = 6;
            }
            if exponent < -4 || i64::from(exponent) >= limit as i64 {
                let text = format!("{digits_text}e{exponent}");
                return upper(with_exponent(&text), verb == 'G');
            }
            plain(digits_text, exponent)
        }
    }
}

fn split_exponent(text: &str) -> (&str, i32) {
    let (digits, exponent) = text.split_once('e').unwrap_or((text, "0"));
    (digits, exponent.parse().unwrap_or(0))
}

/// Writes the exponent with a sign and at least two digits.
fn with_exponent(text: &str) -> String {
    let (digits, exponent) = split_exponent(text);
    let sign = if exponent < 0 { '-' } else { '+' };
    format!("{digits}e{sign}{:02}", exponent.unsigned_abs())
}

/// Implements `neon_abi::runtime::GO_PANIC`.
///
/// # Safety
///
/// `message` must point to `length` initialized bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn neon_go_panic(message: *const u8, length: i64) {
    // SAFETY: guaranteed by the caller.
    panic(&String::from_utf8_lossy(unsafe { bytes(message, length) }));
}

fn panic(message: &str) -> ! {
    print_error(&format!("panic: {message}\n"));
    exit(2)
}

// What is wrong with an index. `neon_abi::runtime` has the same constants and describes them.
const INDEX: i32 = 0;
const HIGH_LENGTH: i32 = 1;
const HIGH_CAPACITY: i32 = 2;
const LOW: i32 = 3;
const LIMIT_LENGTH: i32 = 4;
const LIMIT_CAPACITY: i32 = 5;
const HIGH: i32 = 6;
const LOW_OF_THREE: i32 = 7;

/// Implements `neon_abi::runtime::GO_BOUNDS`.
#[unsafe(no_mangle)]
pub extern "C" fn neon_go_bounds(problem: i32, index: i64, limit: i64, is_unsigned: i32) {
    panic(&describe_bounds(problem, index, limit, is_unsigned != 0));
}

fn describe_bounds(problem: i32, index: i64, limit: i64, is_unsigned: bool) -> String {
    let is_negative = index < 0 && !is_unsigned;
    // The limit does not matter for negative numbers.
    let y = if is_negative {
        String::new()
    } else {
        limit.to_string()
    };
    let x = if is_unsigned {
        index.cast_unsigned().to_string()
    } else {
        index.to_string()
    };
    let (range, limit) = match problem {
        INDEX => (format!("[{x}]"), "length"),
        HIGH_LENGTH => (format!("[:{x}]"), "length"),
        HIGH_CAPACITY => (format!("[:{x}]"), "capacity"),
        LOW => (format!("[{x}:{y}]"), ""),
        LIMIT_LENGTH => (format!("[::{x}]"), "length"),
        LIMIT_CAPACITY => (format!("[::{x}]"), "capacity"),
        HIGH => (format!("[:{x}:{y}]"), ""),
        LOW_OF_THREE => (format!("[{x}:{y}:]"), ""),
        _ => (format!("[{x}]"), ""),
    };
    let what = if problem == INDEX {
        "index"
    } else {
        "slice bounds"
    };
    let end = if is_negative || limit.is_empty() {
        String::new()
    } else {
        format!(" with {limit} {y}")
    };
    format!("runtime error: {what} out of range {range}{end}")
}

/// The most bytes that Go allocates at once.
const MAXIMUM: i64 = 1 << 48;

/// The sizes in bytes of the objects that Go allocates, up to 32 KB.
const SIZES: [i64; 68] = [
    0, 8, 16, 24, 32, 48, 64, 80, 96, 112, 128, 144, 160, 176, 192, 208, 224, 240, 256, 288, 320,
    352, 384, 416, 448, 480, 512, 576, 640, 704, 768, 896, 1024, 1152, 1280, 1408, 1536, 1792,
    2048, 2304, 2688, 3072, 3200, 3456, 4096, 4864, 5376, 6144, 6528, 6784, 6912, 8192, 9472, 9728,
    10240, 10880, 12288, 13568, 14336, 16384, 18432, 19072, 20480, 21760, 24576, 27264, 28672,
    32768,
];

/// Returns how many bytes Go allocates for an object of a size.
fn allocated_size(size: i64, has_pointers: bool) -> i64 {
    const PAGE: i64 = 8192;
    // Larger objects with pointers have a header, which does not count as part of them.
    let header = if has_pointers && size > 512 { 8 } else { 0 };
    if size > 32768 - 8 {
        return (size + PAGE - 1) / PAGE * PAGE;
    }
    let index = SIZES.partition_point(|&class| class < size + header);
    SIZES[index] - header
}

/// Implements `neon_abi::runtime::GO_GROW`.
#[unsafe(no_mangle)]
pub extern "C" fn neon_go_grow(old: i64, needed: i64, size: i64, has_pointers: i32) -> i64 {
    let mut capacity = old;
    if needed > old.saturating_mul(2) {
        capacity = needed;
    } else if old < 256 {
        capacity = 2 * old;
    } else {
        while capacity < needed {
            capacity += (capacity + 3 * 256) / 4;
        }
    }
    if size <= 0 {
        return needed;
    }
    match capacity.checked_mul(size) {
        Some(bytes) if bytes <= MAXIMUM => allocated_size(bytes, has_pointers != 0) / size,
        _ => panic("runtime error: growslice: len out of range"),
    }
}

/// Implements `neon_abi::runtime::GO_CHECK_MAKE`.
#[unsafe(no_mangle)]
pub extern "C" fn neon_go_check_make(length: i64, capacity: i64, size: i64) {
    let fits = |count: i64| count >= 0 && count.checked_mul(size).is_some_and(|b| b <= MAXIMUM);
    if !fits(length) {
        panic("runtime error: makeslice: len out of range");
    }
    if !fits(capacity) || length > capacity {
        panic("runtime error: makeslice: cap out of range");
    }
}

/// Implements `neon_abi::runtime::GO_DECODE`.
///
/// # Safety
///
/// `array` must be an array of bytes with these.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn neon_go_decode(array: Reference, start: i64, end: i64) -> i64 {
    // SAFETY: guaranteed by the caller. Nothing changes the array in the meantime.
    let bytes = unsafe { part(array, start, end - start) };
    let (character, length) = decode(bytes);
    i64::from(u32::from(character)) | length << 32
}

/// Returns the first character and its length.
fn decode(bytes: &[u8]) -> (char, i64) {
    let lengths = 1..=bytes.len().min(4);
    let mut characters = lengths.filter_map(|length| {
        let text = std::str::from_utf8(&bytes[..length]).ok()?;
        Some((text.chars().next()?, length as i64))
    });
    characters
        .next()
        .unwrap_or((char::REPLACEMENT_CHARACTER, 1))
}

/// Formats a number like Go's `%v`: the fewest digits that identify it, with an exponent
/// unless that is from -4 to 5. `value` is the same number as `number`, whose type decides how
/// many digits are needed.
fn format_float<T>(number: T, value: f64) -> String
where
    T: LowerExp + FromStr + PartialEq + Copy,
    T::Err: PartialEq,
{
    if value.is_nan() {
        return "NaN".to_owned();
    }
    if value.is_infinite() {
        return if value > 0.0 { "+Inf" } else { "-Inf" }.to_owned();
    }
    let text = shortest(number);
    let (digits, exponent) = split_exponent(&text);
    if (-4..6).contains(&exponent) {
        return plain(digits, exponent);
    }
    with_exponent(&text)
}

/// Returns the fewest digits that identify a number, as in `-1.25e-7`.
fn shortest<T>(number: T) -> String
where
    T: LowerExp + FromStr + PartialEq + Copy,
    T::Err: PartialEq,
{
    // If two numbers with that many digits are equally close, Go takes the even one, as rounding
    // to a number of digits does.
    let text = format!("{number:e}");
    let mantissa = text.split('e').next().unwrap_or_default();
    let digits = mantissa.bytes().filter(u8::is_ascii_digit).count();
    let rounded = format!("{number:.*e}", digits - 1);
    if rounded.parse() == Ok(number) {
        rounded
    } else {
        text
    }
}

/// Writes a number in scientific notation without its exponent.
fn plain(digits: &str, exponent: i32) -> String {
    let (sign, digits) = match digits.strip_prefix('-') {
        Some(digits) => ("-", digits),
        None => ("", digits),
    };
    let digits = digits.replace('.', "");
    let count = exponent.unsigned_abs() as usize;
    if exponent < 0 {
        return format!("{sign}0.{}{digits}", "0".repeat(count - 1));
    }
    let digits = format!("{digits:0<width$}", width = count + 1);
    let (whole, fraction) = digits.split_at(count + 1);
    let point = if fraction.is_empty() { "" } else { "." };
    format!("{sign}{whole}{point}{fraction}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constants_match_the_abi() {
        use neon_abi::runtime;
        assert_eq!(INDEX, runtime::GO_INDEX);
        assert_eq!(HIGH_LENGTH, runtime::GO_HIGH_LENGTH);
        assert_eq!(HIGH_CAPACITY, runtime::GO_HIGH_CAPACITY);
        assert_eq!(LOW, runtime::GO_LOW);
        assert_eq!(LIMIT_LENGTH, runtime::GO_LIMIT_LENGTH);
        assert_eq!(LIMIT_CAPACITY, runtime::GO_LIMIT_CAPACITY);
        assert_eq!(HIGH, runtime::GO_HIGH);
        assert_eq!(LOW_OF_THREE, runtime::GO_LOW_OF_THREE);
    }

    /// The messages are those of Go 1.27.
    #[test]
    fn wrong_indices_are_described_like_in_go() {
        for (problem, index, limit, message) in [
            (INDEX, 5, 3, "index out of range [5] with length 3"),
            (INDEX, -5, 3, "index out of range [-5]"),
            (LOW, 5, 3, "slice bounds out of range [5:3]"),
            (LOW, -5, 3, "slice bounds out of range [-5:]"),
            (
                HIGH_CAPACITY,
                5,
                4,
                "slice bounds out of range [:5] with capacity 4",
            ),
            (
                LIMIT_LENGTH,
                5,
                3,
                "slice bounds out of range [::5] with length 3",
            ),
            (HIGH, 4, 1, "slice bounds out of range [:4:1]"),
            (LOW_OF_THREE, 3, 2, "slice bounds out of range [3:2:]"),
        ] {
            let text = describe_bounds(problem, index, limit, false);
            assert_eq!(text, format!("runtime error: {message}"));
        }
        let text = describe_bounds(INDEX, -1, 3, true);
        assert!(
            text.contains("[18446744073709551615] with length 3"),
            "{text}"
        );
    }

    /// The numbers are those of Go 1.27 for a slice of strings that `append` extends by one.
    #[test]
    fn slices_grow_like_in_go() {
        let mut capacity = 0;
        for expected in [1, 2, 4, 8, 16, 32, 71, 143, 303, 591, 1023, 1535, 2560] {
            capacity = neon_go_grow(capacity, capacity + 1, 16, 1);
            assert_eq!(capacity, expected);
        }
        assert_eq!(neon_go_grow(0, 5, 1, 0), 8);
        assert_eq!(neon_go_grow(4, 5, 0, 0), 5);
    }

    #[test]
    fn invalid_utf_8_is_replaced() {
        assert_eq!(decode(b"ab"), ('a', 1));
        assert_eq!(decode("\u{20ac}x".as_bytes()), ('\u{20ac}', 3));
        assert_eq!(decode(b"\xe2\x82"), ('\u{fffd}', 1));
        assert_eq!(decode(b"\xff"), ('\u{fffd}', 1));
    }

    /// The expected texts are what `fmt.Println` of Go 1.27 prints.
    #[test]
    fn floats_look_like_in_go() {
        for (value, text) in [
            (0.0, "0"),
            (-0.0, "-0"),
            (3.0, "3"),
            (-2.5, "-2.5"),
            (100_000.0, "100000"),
            (123_456.75, "123456.75"),
            (1_234_567.0, "1.234567e+06"),
            (1e21, "1e+21"),
            (0.0001, "0.0001"),
            (0.00012, "0.00012"),
            (1e-5, "1e-05"),
            (5e-324, "5e-324"),
            (1.0 / 3.0, "0.3333333333333333"),
            (2_377_685_649_474_205.0 / 4.0, "5.944214123685512e+14"),
            (2_377_685_649_474_207.0 / 4.0, "5.944214123685518e+14"),
            (f64::NAN, "NaN"),
            (f64::INFINITY, "+Inf"),
            (f64::NEG_INFINITY, "-Inf"),
        ] {
            assert_eq!(format_float(value, value), text);
        }
        assert_eq!(format_float(0.1_f32, 0.1_f32.into()), "0.1");
        assert_eq!(format_float(16_777_216_f32, 16_777_216.0), "1.6777216e+07");
    }
}
