//! What only Go programs need.

use std::fmt::LowerExp;
use std::str::FromStr;

use neon_platform::exit;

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

/// Implements `neon_abi::runtime::GO_PANIC`.
///
/// # Safety
///
/// `message` must point to `length` initialized bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn neon_go_panic(message: *const u8, length: i64) {
    // SAFETY: guaranteed by the caller.
    let message = String::from_utf8_lossy(unsafe { bytes(message, length) });
    print_error(&format!("panic: {message}\n"));
    exit(2)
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
    // Rust also produces the fewest digits, as in `-1.25e-7`. If two numbers with that many
    // digits are equally close, Go takes the even one, as rounding to a number of digits does.
    let mut text = format!("{number:e}");
    let mantissa = text.split('e').next().unwrap_or_default();
    let digits = mantissa.bytes().filter(u8::is_ascii_digit).count();
    let rounded = format!("{number:.*e}", digits - 1);
    if rounded.parse() == Ok(number) {
        text = rounded;
    }
    let (digits, exponent) = text.split_once('e').unwrap_or((&text, "0"));
    let exponent: i32 = exponent.parse().unwrap_or(0);
    if (-4..6).contains(&exponent) {
        return plain(digits, exponent);
    }
    let sign = if exponent < 0 { '-' } else { '+' };
    format!("{digits}e{sign}{:02}", exponent.unsigned_abs())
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
    use super::format_float;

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
