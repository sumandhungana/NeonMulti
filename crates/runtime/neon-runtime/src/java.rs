//! Services with Java semantics.

use std::fmt::{Display, LowerExp};

use crate::print;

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
