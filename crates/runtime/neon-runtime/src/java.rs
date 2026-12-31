//! Services with Java semantics.

use std::fmt::{Display, LowerExp};
use std::ops::Neg;
use std::str::FromStr;
use std::sync::atomic::{AtomicI32, Ordering};

use crate::array::{
    Reference, elements, from_parts, from_slice, has_room, new_like, set_reference,
};
use crate::{fail, print, print_error, print_utf16};
use neon_platform::LINE_SEPARATOR;

/// Implements `neon_abi::runtime::JAVA_PRINT_F32`.
#[unsafe(no_mangle)]
pub extern "C" fn neon_java_print_f32(value: f32) {
    print(&format_float(value, value.abs().into()));
}

/// Implements `neon_abi::runtime::JAVA_PRINT_F64`.
#[unsafe(no_mangle)]
pub extern "C" fn neon_java_print_f64(value: f64) {
    print(&format_float(value, value.abs()));
}

/// Implements `neon_abi::runtime::JAVA_POW`.
#[unsafe(no_mangle)]
pub extern "C" fn neon_java_pow(base: f64, exponent: f64) -> f64 {
    // C defines these cases as 1.
    if exponent.is_nan() || (exponent.is_infinite() && base.abs() == 1.0) {
        return f64::NAN;
    }
    base.powf(exponent)
}

/// The type indices of strings and of arrays of characters.
static STRING: AtomicI32 = AtomicI32::new(0);
static CHARACTERS: AtomicI32 = AtomicI32::new(0);

fn header(ty: &AtomicI32) -> i64 {
    ty.load(Ordering::Relaxed).into()
}

/// Implements `neon_abi::runtime::JAVA_START`.
#[unsafe(no_mangle)]
pub extern "C" fn neon_java_start(string: i32, characters: i32) {
    STRING.store(string, Ordering::Relaxed);
    CHARACTERS.store(characters, Ordering::Relaxed);
}

/// Implements `neon_abi::runtime::JAVA_IDENTITY`.
#[unsafe(no_mangle)]
#[allow(clippy::cast_possible_truncation, reason = "any bits will do")]
pub extern "C" fn neon_java_identity(object: Reference) -> i32 {
    // Objects do not move. All are aligned, so the lowest bits are always zero.
    let address = object.map_or(0, |object| object.addr().get()) as u64;
    ((address >> 3) ^ (address >> 34)) as i32 & i32::MAX
}

// Strings are arrays of UTF-16 code units. The functions below share this contract:
// each reference must be null or refer to an array of 16-bit elements.

/// Views the code units of a string.
///
/// # Safety
///
/// See above. Strings never change, but arrays of characters can.
unsafe fn units<'a>(string: Reference) -> &'a [u16] {
    // SAFETY: guaranteed by the caller.
    unsafe { elements(string) }
}

fn string(text: &str) -> Reference {
    from_slice(header(&STRING), &text.encode_utf16().collect::<Vec<_>>())
}

/// Implements `neon_abi::runtime::JAVA_PRINT_STRING`.
///
/// # Safety
///
/// `string` must be a string or null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn neon_java_print_string(string: Reference) {
    if string.is_none() {
        print("null");
    } else {
        // SAFETY: guaranteed by the caller.
        print_utf16(unsafe { units(string) });
    }
}

/// Implements `neon_abi::runtime::JAVA_FAIL`.
///
/// # Safety
///
/// `message` must be a string or null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn neon_java_fail(message: Reference) {
    // SAFETY: guaranteed by the caller.
    let message = String::from_utf16_lossy(unsafe { units(message) });
    fail(&format!("Exception in thread \"main\" {message}"))
}

/// Implements `neon_abi::runtime::JAVA_PRINT_ERROR`.
///
/// # Safety
///
/// `text` must be a string or null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn neon_java_print_error(text: Reference) {
    // SAFETY: guaranteed by the caller.
    let text = String::from_utf16_lossy(unsafe { units(text) });
    print_error(&text);
}

/// Implements `neon_abi::runtime::JAVA_LINE_SEPARATOR`.
#[unsafe(no_mangle)]
pub extern "C" fn neon_java_line_separator() -> Reference {
    string(LINE_SEPARATOR)
}

/// Implements `neon_abi::runtime::JAVA_ARGUMENTS`.
#[unsafe(no_mangle)]
pub extern "C" fn neon_java_arguments(array_type: i32) -> Reference {
    let arguments: Vec<_> = std::env::args_os().skip(1).collect();
    let empty: Vec<Reference> = vec![None; arguments.len()];
    let array = from_slice(array_type.into(), &empty)?;
    // Creating the strings can collect garbage.
    let _root = neon_gc::protect(array.cast());
    for (index, argument) in arguments.iter().enumerate() {
        let text = string(&argument.to_string_lossy());
        // SAFETY: the array was created with room for as many references.
        unsafe { set_reference(array, index, text) };
    }
    Some(array)
}

/// Implements `neon_abi::runtime::JAVA_JOIN`.
///
/// # Safety
///
/// `left` and `right` must be strings.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn neon_java_join(left: Reference, right: Reference) -> Reference {
    // SAFETY: guaranteed by the caller.
    let (left, right) = unsafe { (units(left), units(right)) };
    if i32::try_from(left.len() + right.len()).is_err() {
        fail(
            "Exception in thread \"main\" java.lang.OutOfMemoryError: Overflow: String length out of range",
        );
    }
    from_parts(header(&STRING), [left, right])
}

/// Implements `neon_abi::runtime::JAVA_NEW_LIKE`.
///
/// # Safety
///
/// `array` must be an array of references.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn neon_java_new_like(array: Reference, length: i32) -> Reference {
    // SAFETY: guaranteed by the caller.
    unsafe { new_like(array, length) }
}

/// Implements `neon_abi::runtime::JAVA_HAS_ROOM`.
#[unsafe(no_mangle)]
pub extern "C" fn neon_java_has_room(length: i32, element_size: i32) -> i32 {
    has_room(length, element_size).into()
}

/// Implements `neon_abi::runtime::JAVA_SLICE`.
///
/// # Safety
///
/// `string` must be a string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn neon_java_slice(string: Reference, start: i32, length: i32) -> Reference {
    // SAFETY: guaranteed by the caller.
    let units = unsafe { units(string) };
    let range = usize::try_from(start)
        .ok()
        .zip(usize::try_from(length).ok())
        .and_then(|(start, length)| units.get(start..start.checked_add(length)?));
    from_slice(header(&STRING), range.unwrap_or_default())
}

/// Implements `neon_abi::runtime::JAVA_FROM_PART`.
///
/// # Safety
///
/// `characters` must be an array of characters.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn neon_java_from_part(
    characters: Reference,
    start: i32,
    length: i32,
) -> Reference {
    // SAFETY: strings and arrays of characters have the same layout.
    unsafe { neon_java_slice(characters, start, length) }
}

/// Implements `neon_abi::runtime::JAVA_FROM_CHARS`.
///
/// # Safety
///
/// `characters` must be an array of characters.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn neon_java_from_chars(characters: Reference) -> Reference {
    // SAFETY: guaranteed by the caller.
    from_slice(header(&STRING), unsafe { units(characters) })
}

/// Implements `neon_abi::runtime::JAVA_TO_CHARS`.
///
/// # Safety
///
/// `string` must be a string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn neon_java_to_chars(string: Reference) -> Reference {
    // SAFETY: guaranteed by the caller.
    from_slice(header(&CHARACTERS), unsafe { units(string) })
}

/// Implements `neon_abi::runtime::JAVA_TEXT_I64`.
#[unsafe(no_mangle)]
pub extern "C" fn neon_java_text_i64(value: i64) -> Reference {
    // Long enough for the smallest number with its sign.
    let mut units = [0; 20];
    let mut start = units.len();
    let mut rest = value.unsigned_abs();
    loop {
        start -= 1;
        // A digit always fits.
        units[start] = u16::from(b'0') + u16::try_from(rest % 10).unwrap_or(0);
        rest /= 10;
        if rest == 0 {
            break;
        }
    }
    if value < 0 {
        start -= 1;
        units[start] = u16::from(b'-');
    }
    from_slice(header(&STRING), &units[start..])
}

/// Implements `neon_abi::runtime::JAVA_TEXT_F32`.
#[unsafe(no_mangle)]
pub extern "C" fn neon_java_text_f32(value: f32) -> Reference {
    string(&format_float(value, value.abs().into()))
}

/// Implements `neon_abi::runtime::JAVA_TEXT_F64`.
#[unsafe(no_mangle)]
pub extern "C" fn neon_java_text_f64(value: f64) -> Reference {
    string(&format_float(value, value.abs()))
}

/// Implements `neon_abi::runtime::JAVA_IS_NUMBER`.
///
/// # Safety
///
/// `text` must be a string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn neon_java_is_number(text: Reference) -> i32 {
    // SAFETY: guaranteed by the caller.
    parse_double(unsafe { units(text) }).is_some().into()
}

/// Implements `neon_abi::runtime::JAVA_PARSE_F64`.
///
/// # Safety
///
/// `text` must be a string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn neon_java_parse_f64(text: Reference) -> f64 {
    // SAFETY: guaranteed by the caller.
    parse_double(unsafe { units(text) }).unwrap_or(f64::NAN)
}

/// Implements `neon_abi::runtime::JAVA_PARSE_F32`.
///
/// # Safety
///
/// `text` must be a string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn neon_java_parse_f32(text: Reference) -> f32 {
    // SAFETY: guaranteed by the caller. Rounding the `double` would round twice.
    parse_number(unsafe { units(text) }).unwrap_or(f32::NAN)
}

/// Implements `neon_abi::runtime::JAVA_BITS_F32`.
#[unsafe(no_mangle)]
pub extern "C" fn neon_java_bits_f32(value: f32) -> i32 {
    let bits = if value.is_nan() {
        0x7fc0_0000
    } else {
        value.to_bits()
    };
    bits.cast_signed()
}

/// Implements `neon_abi::runtime::JAVA_BITS_F64`.
#[unsafe(no_mangle)]
pub extern "C" fn neon_java_bits_f64(value: f64) -> i64 {
    let bits = if value.is_nan() {
        0x7ff8_0000_0000_0000
    } else {
        value.to_bits()
    };
    bits.cast_signed()
}

/// Parses a decimal number like `Double.parseDouble`.
fn parse_double(units: &[u16]) -> Option<f64> {
    parse_number(units)
}

/// Parses a decimal number to the nearest one of a type.
fn parse_number<T: FromStr + Neg<Output = T>>(units: &[u16]) -> Option<T> {
    let text = String::from_utf16(units).ok()?;
    let text = text.trim_matches(|c| c <= ' ');
    let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
    match digits {
        "NaN" => return "NaN".parse().ok(),
        "Infinity" => return text.replace("Infinity", "inf").parse().ok(),
        _ => {}
    }
    let digits = digits.strip_suffix(['f', 'F', 'd', 'D']).unwrap_or(digits);
    // Rust also accepts names such as `inf`, which Java does not.
    let is_decimal = digits.starts_with(|c: char| c.is_ascii_digit() || c == '.')
        && digits
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '.' | 'e' | 'E' | '+' | '-'));
    if !is_decimal {
        return None;
    }
    let value: T = digits.parse().ok()?;
    Some(if text.starts_with('-') { -value } else { value })
}

/// Implements `neon_abi::runtime::JAVA_UPPER`.
///
/// # Safety
///
/// `text` must be a string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn neon_java_upper(text: Reference) -> Reference {
    // SAFETY: guaranteed by the caller.
    map_text(unsafe { units(text) }, str::to_uppercase)
}

/// Implements `neon_abi::runtime::JAVA_LOWER`.
///
/// # Safety
///
/// `text` must be a string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn neon_java_lower(text: Reference) -> Reference {
    // SAFETY: guaranteed by the caller.
    map_text(unsafe { units(text) }, str::to_lowercase)
}

/// Implements `neon_abi::runtime::JAVA_READ_LINE`.
#[unsafe(no_mangle)]
pub extern "C" fn neon_java_read_line() -> Reference {
    print_error("");
    match neon_scheduler::outside(neon_platform::read_line) {
        Ok(line) if !line.is_empty() => string(&String::from_utf8_lossy(&line)),
        _ => None,
    }
}

/// The beginning of 2026, when all programs start for which a seed decides about turns.
const FIRST_DAY: i64 = 1_767_225_600_000;

/// Implements `neon_abi::runtime::JAVA_MILLIS`.
#[unsafe(no_mangle)]
pub extern "C" fn neon_java_millis() -> i64 {
    neon_scheduler::time().map_or_else(neon_platform::milliseconds, |time| {
        FIRST_DAY.saturating_add_unsigned(time / 1_000_000)
    })
}

/// Implements `neon_abi::runtime::JAVA_NANOS`.
#[unsafe(no_mangle)]
pub extern "C" fn neon_java_nanos() -> i64 {
    neon_scheduler::time().map_or_else(neon_platform::nanoseconds, |time| {
        i64::try_from(time).unwrap_or(i64::MAX)
    })
}

/// Implements `neon_abi::runtime::JAVA_RANDOM`.
#[unsafe(no_mangle)]
pub extern "C" fn neon_java_random() -> i64 {
    match neon_platform::random() {
        Ok(bytes) => i64::from_ne_bytes(bytes),
        // Numbers that somebody could guess would be worse than none.
        Err(error) => fail(&format!("cannot get random numbers: {error}")),
    }
}

/// Implements `neon_abi::runtime::JAVA_EXIT`.
#[unsafe(no_mangle)]
pub extern "C" fn neon_java_exit(code: i32) {
    print_error("");
    neon_platform::exit(code)
}

/// Implements `neon_abi::runtime::JAVA_LETTER`.
#[unsafe(no_mangle)]
pub extern "C" fn neon_java_letter(character: i32) -> i32 {
    let character = u32::try_from(character).ok().and_then(char::from_u32);
    character.map_or(0, |character| {
        i32::from(character.is_alphabetic())
            | i32::from(character.is_uppercase()) << 1
            | i32::from(character.is_lowercase()) << 2
    })
}

/// Implements `neon_abi::runtime::JAVA_PROCESSORS`.
#[unsafe(no_mangle)]
pub extern "C" fn neon_java_processors() -> i32 {
    i32::try_from(neon_platform::processors()).unwrap_or(i32::MAX)
}

/// Implements `neon_abi::runtime::JAVA_MEMORY`.
#[unsafe(no_mangle)]
pub extern "C" fn neon_java_memory(kind: i32) -> i64 {
    let bytes = match kind {
        0 => neon_gc::reserved(),
        1 => neon_gc::used(),
        _ => neon_gc::maximum(),
    };
    i64::try_from(bytes).unwrap_or(i64::MAX)
}

/// Applies a function to text, leaving halves of characters as they are.
fn map_text(units: &[u16], map: fn(&str) -> String) -> Reference {
    let mut result = Vec::new();
    let mut text = String::new();
    for character in char::decode_utf16(units.iter().copied()) {
        match character {
            Ok(character) => text.push(character),
            Err(error) => {
                result.extend(map(&text).encode_utf16());
                text.clear();
                result.push(error.unpaired_surrogate());
            }
        }
    }
    result.extend(map(&text).encode_utf16());
    from_slice(header(&STRING), &result)
}

/// Formats a number like `Double.toString` and `Float.toString` since Java 19:
/// the shortest digits that identify the value, at least one of them after the
/// point, in scientific notation outside of 10^-3 to 10^7.
fn format_float<T>(value: T, magnitude: f64) -> String
where
    T: Copy + PartialEq + Display + LowerExp + std::str::FromStr,
{
    if magnitude.is_nan() {
        return "NaN".to_owned();
    }
    if magnitude.is_infinite() || magnitude == 0.0 {
        let sign = if value.to_string().starts_with('-') {
            "-"
        } else {
            ""
        };
        let text = if magnitude == 0.0 { "0.0" } else { "Infinity" };
        return format!("{sign}{text}");
    }

    let mut scientific = format!("{value:e}");
    // Among decimals of that length, Java picks the closest, or the even one of
    // two equally close. It also considers two digits where one is enough: the
    // smallest double is 4.9E-324 rather than 5.0E-324.
    let fraction_digits = scientific
        .split_once('.')
        .and_then(|(_, rest)| rest.find('e'))
        .unwrap_or(1);
    let closest = format!("{value:.fraction_digits$e}");
    if closest.parse().ok() == Some(value) {
        scientific = closest;
    }
    let (mantissa, exponent) = scientific.split_once('e').unwrap_or((&scientific, "0"));
    let (sign, mantissa) = match mantissa.strip_prefix('-') {
        Some(mantissa) => ("-", mantissa),
        None => ("", mantissa),
    };
    let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, "0"));
    if !(1e-3..1e7).contains(&magnitude) {
        return format!("{sign}{whole}.{fraction}E{exponent}");
    }

    let digits = format!("{whole}{}", fraction.trim_end_matches('0'));
    let exponent: i32 = exponent.parse().unwrap_or(0);
    let Ok(point) = usize::try_from(exponent + 1) else {
        let zeros = "0".repeat(exponent.unsigned_abs() as usize - 1);
        return format!("{sign}0.{zeros}{digits}");
    };
    if point == 0 {
        format!("{sign}0.{digits}")
    } else if digits.len() <= point {
        format!("{sign}{digits:0<point$}.0")
    } else {
        format!("{sign}{}.{}", &digits[..point], &digits[point..])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_doubles_like_java() {
        // The nearest `double` is exactly between two of `float`, and would round down.
        let between: Vec<_> = "1.00000005960464477540".encode_utf16().collect();
        assert_eq!(parse_number(&between), Some(1.000_000_1_f32));
        let parse = |text: &str| parse_double(&text.encode_utf16().collect::<Vec<_>>());
        assert_eq!(parse(" -1.5e3 "), Some(-1500.0));
        assert_eq!(parse("+.5f"), Some(0.5));
        assert_eq!(parse("1.D"), Some(1.0));
        assert_eq!(parse("-Infinity"), Some(f64::NEG_INFINITY));
        assert!(parse("NaN").is_some_and(f64::is_nan));
        for text in [
            "", " ", "x", "1x", "inf", "nan", ".", "1e", "--1", "1 2", "0x10",
        ] {
            assert_eq!(parse(text), None, "{text:?}");
        }
    }

    #[test]
    fn returns_the_same_bits_for_every_nan() {
        assert_eq!(neon_java_bits_f32(-1.5), 0xbfc0_0000_u32.cast_signed());
        assert_eq!(neon_java_bits_f32(f32::from_bits(0xffc0_0001)), 0x7fc0_0000);
        assert_eq!(neon_java_bits_f64(-0.0), i64::MIN);
        assert_eq!(
            neon_java_bits_f64(f64::from_bits(0xfff8_0000_0000_0001)),
            0x7ff8_0000_0000_0000
        );
    }

    #[test]
    fn formats_integers() {
        for value in [0, 7, -1, 10, -120, i64::MAX, i64::MIN] {
            // SAFETY: the function returns a string.
            let text = unsafe { units(neon_java_text_i64(value)) };
            assert_eq!(String::from_utf16_lossy(text), value.to_string());
        }
    }

    #[test]
    fn formats_doubles_like_java() {
        for (value, expected) in [
            (0.0, "0.0"),
            (-0.0, "-0.0"),
            (1.0, "1.0"),
            (-1.5, "-1.5"),
            (100.0, "100.0"),
            (0.1 + 0.2, "0.30000000000000004"),
            (123_456.789, "123456.789"),
            (0.001, "0.001"),
            (0.05, "0.05"),
            (0.000_999, "9.99E-4"),
            (9_999_999.0, "9999999.0"),
            (1e7, "1.0E7"),
            (1.234e10, "1.234E10"),
            (1e23, "1.0E23"),
            (2e-323, "2.0E-323"),
            (f64::from_bits(1), "4.9E-324"),
            (f64::MAX, "1.7976931348623157E308"),
            (f64::INFINITY, "Infinity"),
            (f64::NEG_INFINITY, "-Infinity"),
            (f64::NAN, "NaN"),
        ] {
            assert_eq!(format_float(value, value.abs()), expected);
        }
    }

    #[test]
    fn formats_floats_with_their_own_precision() {
        for (value, expected) in [
            (0.1, "0.1"),
            (16_777_216.0, "1.6777216E7"),
            (f32::from_bits(0x4a36_0b61), "2982616.2"),
            (f32::from_bits(0x4a36_0b63), "2982616.8"),
            (f32::from_bits(1), "1.4E-45"),
            (f32::MAX, "3.4028235E38"),
        ] {
            assert_eq!(format_float::<f32>(value, value.into()), expected);
        }
    }
}
