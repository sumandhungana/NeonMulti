//! Exact numbers, for constants.

use std::cmp::Ordering;
use std::fmt;

/// The most bits that a numerator or denominator can have. Go calculates exactly within the
/// same limit.
const MAXIMUM_BITS: usize = 4096;

/// An integer that is not negative: digits to base 2^32, the lowest first and the highest not
/// zero.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Natural(Vec<u32>);

impl Natural {
    fn new(mut digits: Vec<u32>) -> Self {
        while digits.last() == Some(&0) {
            digits.pop();
        }
        Self(digits)
    }

    fn one() -> Self {
        Self(vec![1])
    }

    fn from_u64(value: u64) -> Self {
        Self::new(vec![value as u32, (value >> 32) as u32])
    }

    fn is_zero(&self) -> bool {
        self.0.is_empty()
    }

    fn is_one(&self) -> bool {
        self.0 == [1]
    }

    fn bits(&self) -> usize {
        self.0.last().map_or(0, |highest| {
            self.0.len() * 32 - highest.leading_zeros() as usize
        })
    }

    fn digit(&self, index: usize) -> u32 {
        self.0.get(index).copied().unwrap_or(0)
    }

    fn compare(&self, other: &Self) -> Ordering {
        let length = self.0.len().cmp(&other.0.len());
        length.then_with(|| self.0.iter().rev().cmp(other.0.iter().rev()))
    }

    fn add(&self, other: &Self) -> Self {
        let mut carry = 0;
        let mut digits = Vec::new();
        for index in 0..=self.0.len().max(other.0.len()) {
            carry += u64::from(self.digit(index)) + u64::from(other.digit(index));
            digits.push(carry as u32);
            carry >>= 32;
        }
        Self::new(digits)
    }

    /// Subtracts a number that is not greater.
    fn subtract(&self, other: &Self) -> Self {
        let mut borrow = false;
        let mut digits = Vec::with_capacity(self.0.len());
        for (index, &digit) in self.0.iter().enumerate() {
            let (digit, first) = digit.overflowing_sub(other.digit(index));
            let (digit, second) = digit.overflowing_sub(u32::from(borrow));
            borrow = first || second;
            digits.push(digit);
        }
        Self::new(digits)
    }

    /// Computes `self * factor + summand`.
    fn multiply_add(&self, factor: u32, summand: u32) -> Self {
        let mut carry = u64::from(summand);
        let mut digits = Vec::with_capacity(self.0.len() + 1);
        for &digit in &self.0 {
            carry += u64::from(digit) * u64::from(factor);
            digits.push(carry as u32);
            carry >>= 32;
        }
        digits.push(carry as u32);
        Self::new(digits)
    }

    fn multiply(&self, other: &Self) -> Self {
        let mut digits = vec![0; self.0.len() + other.0.len()];
        for (start, &factor) in self.0.iter().enumerate() {
            let mut carry = 0;
            for index in 0..=other.0.len() {
                if let Some(digit) = digits.get_mut(start + index) {
                    carry += u64::from(*digit) + u64::from(factor) * u64::from(other.digit(index));
                    *digit = carry as u32;
                    carry >>= 32;
                }
            }
        }
        Self::new(digits)
    }

    fn shift_left(&self, count: usize) -> Self {
        let mut digits = vec![0; count / 32];
        let shift = count % 32;
        let mut carry = 0;
        for &digit in &self.0 {
            let wide = u64::from(digit) << shift | carry;
            digits.push(wide as u32);
            carry = wide >> 32;
        }
        digits.push(carry as u32);
        Self::new(digits)
    }

    fn shift_right(&self, count: usize) -> Self {
        let (skipped, shift) = (count / 32, count % 32);
        let digits = (skipped..self.0.len()).map(|index| {
            let wide = u64::from(self.digit(index + 1)) << 32 | u64::from(self.digit(index));
            (wide >> shift) as u32
        });
        Self::new(digits.collect())
    }

    /// Divides by a number that is not zero, and returns the quotient and the remainder.
    fn divide(&self, divisor: &Self) -> (Self, Self) {
        if divisor.is_one() {
            return (self.clone(), Self(Vec::new()));
        }
        let Some(shift) = self.bits().checked_sub(divisor.bits()) else {
            return (Self(Vec::new()), self.clone());
        };
        let mut quotient = vec![0; shift / 32 + 1];
        let mut rest = self.clone();
        let mut part = divisor.shift_left(shift);
        for bit in (0..=shift).rev() {
            if rest.compare(&part).is_ge() {
                rest = rest.subtract(&part);
                quotient[bit / 32] |= 1 << (bit % 32);
            }
            part = part.shift_right(1);
        }
        (Self::new(quotient), rest)
    }

    fn greatest_common_divisor(&self, other: &Self) -> Self {
        let (mut greater, mut less) = (self.clone(), other.clone());
        while !less.is_zero() && !less.is_one() {
            let (_, rest) = greater.divide(&less);
            greater = std::mem::replace(&mut less, rest);
        }
        if less.is_one() { less } else { greater }
    }
}

/// A fraction in lowest terms.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct Number {
    is_negative: bool,
    numerator: Natural,
    denominator: Natural,
}

/// A bitwise operation on integers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BitOp {
    And,
    Or,
    Xor,
    AndNot,
}

impl From<i64> for Number {
    fn from(value: i64) -> Self {
        Self::integer(value < 0, Natural::from_u64(value.unsigned_abs()))
    }
}

/// The operations that return an `Option` do so because the result can exceed the limit.
impl Number {
    fn integer(is_negative: bool, magnitude: Natural) -> Self {
        Self {
            is_negative: is_negative && !magnitude.is_zero(),
            numerator: magnitude,
            denominator: Natural::one(),
        }
    }

    fn fraction(is_negative: bool, numerator: Natural, denominator: Natural) -> Option<Self> {
        // Finding the divisor of numbers without any limit could take forever.
        if numerator.bits().max(denominator.bits()) > 5 * MAXIMUM_BITS {
            return None;
        }
        let divisor = numerator.greatest_common_divisor(&denominator);
        let number = Self {
            is_negative: is_negative && !numerator.is_zero(),
            numerator: numerator.divide(&divisor).0,
            denominator: denominator.divide(&divisor).0,
        };
        let bits = number.numerator.bits().max(number.denominator.bits());
        (bits <= MAXIMUM_BITS).then_some(number)
    }

    /// Reads digits of a base up to 16, followed by a number of zeros in another base, which
    /// can be negative.
    pub(crate) fn parse(digits: &str, base: u32, scale: u32, zeros: i64) -> Option<Self> {
        let mut magnitude = Natural(Vec::new());
        for digit in digits.chars() {
            magnitude = magnitude.multiply_add(base, digit.to_digit(base)?);
        }
        if magnitude.is_zero() {
            return Some(Self::integer(false, magnitude));
        }
        let count = zeros.unsigned_abs();
        if count > 5 * MAXIMUM_BITS as u64 {
            return None;
        }
        let power = (0..count).fold(Natural::one(), |power, _| power.multiply_add(scale, 0));
        if zeros < 0 {
            Self::fraction(false, magnitude, power)
        } else {
            Self::fraction(false, magnitude.multiply(&power), Natural::one())
        }
    }

    pub(crate) fn is_zero(&self) -> bool {
        self.numerator.is_zero()
    }

    pub(crate) fn is_negative(&self) -> bool {
        self.is_negative
    }

    pub(crate) fn is_integer(&self) -> bool {
        self.denominator.is_one()
    }

    /// The number of bits of an integer without its sign.
    pub(crate) fn bits(&self) -> usize {
        self.numerator.bits()
    }

    pub(crate) fn negate(&self) -> Self {
        Self {
            is_negative: !self.is_negative && !self.is_zero(),
            ..self.clone()
        }
    }

    pub(crate) fn add(&self, other: &Self) -> Option<Self> {
        let lhs = self.numerator.multiply(&other.denominator);
        let rhs = other.numerator.multiply(&self.denominator);
        let (is_negative, sum) = if self.is_negative == other.is_negative {
            (self.is_negative, lhs.add(&rhs))
        } else if lhs.compare(&rhs).is_ge() {
            (self.is_negative, lhs.subtract(&rhs))
        } else {
            (other.is_negative, rhs.subtract(&lhs))
        };
        Self::fraction(
            is_negative,
            sum,
            self.denominator.multiply(&other.denominator),
        )
    }

    pub(crate) fn subtract(&self, other: &Self) -> Option<Self> {
        self.add(&other.negate())
    }

    pub(crate) fn multiply(&self, other: &Self) -> Option<Self> {
        Self::fraction(
            self.is_negative != other.is_negative,
            self.numerator.multiply(&other.numerator),
            self.denominator.multiply(&other.denominator),
        )
    }

    /// Divides by a number that is not zero.
    pub(crate) fn divide(&self, other: &Self) -> Option<Self> {
        Self::fraction(
            self.is_negative != other.is_negative,
            self.numerator.multiply(&other.denominator),
            self.denominator.multiply(&other.numerator),
        )
    }

    /// Divides integers, rounding toward zero, and returns the quotient and the remainder. The
    /// divisor must not be zero.
    pub(crate) fn divide_integers(&self, other: &Self) -> (Self, Self) {
        let (quotient, rest) = self.numerator.divide(&other.numerator);
        (
            Self::integer(self.is_negative != other.is_negative, quotient),
            Self::integer(self.is_negative, rest),
        )
    }

    /// Multiplies an integer by a power of two.
    pub(crate) fn shift_left(&self, count: usize) -> Self {
        Self::integer(self.is_negative, self.numerator.shift_left(count))
    }

    /// Divides an integer by a power of two, rounding down.
    pub(crate) fn shift_right(&self, count: usize) -> Self {
        if !self.is_negative {
            return Self::integer(false, self.numerator.shift_right(count));
        }
        let one = Natural::one();
        let shifted = self.numerator.subtract(&one).shift_right(count);
        Self::integer(true, shifted.add(&one))
    }

    /// The lowest digits of an integer in two's complement.
    fn digits(&self, count: usize) -> Vec<u32> {
        let mut digits: Vec<u32> = (0..count)
            .map(|index| self.numerator.digit(index))
            .collect();
        if self.is_negative {
            negate_digits(&mut digits);
        }
        digits
    }

    /// Combines integers as if they had infinitely many bits.
    pub(crate) fn combine(&self, op: BitOp, other: &Self) -> Self {
        let count = self.numerator.0.len().max(other.numerator.0.len()) + 1;
        let pairs = self.digits(count).into_iter().zip(other.digits(count));
        let mut digits: Vec<u32> = pairs
            .map(|(lhs, rhs)| match op {
                BitOp::And => lhs & rhs,
                BitOp::Or => lhs | rhs,
                BitOp::Xor => lhs ^ rhs,
                BitOp::AndNot => lhs & !rhs,
            })
            .collect();
        let is_negative = digits.last().is_some_and(|highest| highest >> 31 != 0);
        if is_negative {
            negate_digits(&mut digits);
        }
        Self::integer(is_negative, Natural::new(digits))
    }

    /// The lowest 64 bits of an integer in two's complement.
    pub(crate) fn low_bits(&self) -> i64 {
        let digits = self.digits(2);
        (u64::from(digits[1]) << 32 | u64::from(digits[0])).cast_signed()
    }

    /// Returns the nearest `f64`, ties to even, or `None` if it is infinite.
    pub(crate) fn to_f64(&self) -> Option<f64> {
        let bits = self.round(52, 1023)?;
        Some(f64::from_bits(bits | u64::from(self.is_negative) << 63))
    }

    /// Returns the nearest `f32`, ties to even, or `None` if it is infinite.
    pub(crate) fn to_f32(&self) -> Option<f32> {
        let bits = u32::try_from(self.round(23, 127)?).ok()?;
        Some(f32::from_bits(bits | u32::from(self.is_negative) << 31))
    }

    /// Returns the bits of the nearest floating-point number without its sign, given how many
    /// bits it has for the fraction and what is added to its exponent.
    fn round(&self, fraction_bits: i64, bias: i64) -> Option<u64> {
        if self.is_zero() {
            return Some(0);
        }
        // The quotient has 66 or 67 bits, more than any format.
        let shift = 66 + self.denominator.bits() as i64 - self.numerator.bits() as i64;
        let count = shift.unsigned_abs() as usize;
        let (quotient, rest) = if shift >= 0 {
            self.numerator.shift_left(count).divide(&self.denominator)
        } else {
            self.numerator.divide(&self.denominator.shift_left(count))
        };
        let value = (0..3).fold(0, |value: u128, index| {
            value | u128::from(quotient.digit(index)) << (32 * index)
        });
        let exponent = quotient.bits() as i64 - 1 - shift;
        // The exponent as it is stored; small numbers share the lowest one.
        let stored = (exponent + bias).max(1);
        let dropped = stored - bias - fraction_bits + shift;
        if dropped > 127 {
            return Some(0);
        }
        let mut mantissa = (value >> dropped) as u64;
        let lost = value & ((1 << dropped) - 1);
        let half = 1 << (dropped - 1);
        if lost > half || (lost == half && (!rest.is_zero() || mantissa & 1 == 1)) {
            mantissa += 1;
        }
        // The highest bit of the mantissa, if it is set, raises the exponent by one.
        let bits = ((stored as u64 - 1) << fraction_bits) + mantissa;
        let infinity = (2 * bias as u64 + 1) << fraction_bits;
        (bits < infinity).then_some(bits)
    }

    /// Returns the exact value of a finite number.
    pub(crate) fn from_f64(value: f64) -> Self {
        let bits = value.to_bits();
        let stored = (bits >> 52 & 0x7ff) as i64;
        let fraction = bits & ((1 << 52) - 1);
        let mantissa = if stored == 0 {
            fraction
        } else {
            fraction | 1 << 52
        };
        let zeros = i64::from(mantissa.trailing_zeros() % 64);
        let exponent = stored.max(1) - 1075 + zeros;
        let mantissa = Natural::from_u64(mantissa >> zeros);
        let is_negative = value < 0.0;
        let count = exponent.unsigned_abs() as usize;
        if exponent >= 0 || mantissa.is_zero() {
            Self::integer(is_negative, mantissa.shift_left(count))
        } else {
            Self {
                is_negative,
                numerator: mantissa,
                denominator: Natural::one().shift_left(count),
            }
        }
    }
}

fn negate_digits(digits: &mut [u32]) {
    let mut carry = true;
    for digit in digits {
        (*digit, carry) = (!*digit).overflowing_add(u32::from(carry));
    }
}

impl PartialOrd for Number {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Number {
    fn cmp(&self, other: &Self) -> Ordering {
        let lhs = self.numerator.multiply(&other.denominator);
        let rhs = other.numerator.multiply(&self.denominator);
        match (self.is_negative, other.is_negative) {
            (false, false) => lhs.compare(&rhs),
            (true, true) => rhs.compare(&lhs),
            (true, false) => Ordering::Less,
            (false, true) => Ordering::Greater,
        }
    }
}

impl fmt::Display for Number {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if !self.is_integer() || self.bits() > 128 {
            return match self.to_f64() {
                Some(value) => write!(f, "{value:?}"),
                None => f.write_str("beyond float64"),
            };
        }
        let billion = Natural::from_u64(1_000_000_000);
        let mut rest = self.numerator.clone();
        let mut parts = Vec::new();
        while !rest.is_zero() {
            let (quotient, part) = rest.divide(&billion);
            parts.push(part.digit(0));
            rest = quotient;
        }
        let mut text = parts.pop().unwrap_or(0).to_string();
        for part in parts.iter().rev() {
            text += &format!("{part:09}");
        }
        f.pad_integral(!self.is_negative, "", &text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn number(text: &str) -> Number {
        let (sign, digits) = match text.strip_prefix('-') {
            Some(digits) => (true, digits),
            None => (false, text),
        };
        let (digits, exponent) = digits.split_once('e').unwrap_or((digits, "0"));
        let (whole, fraction) = digits.split_once('.').unwrap_or((digits, ""));
        let zeros = exponent.parse::<i64>().unwrap() - fraction.len() as i64;
        let number = Number::parse(&format!("{whole}{fraction}"), 10, 10, zeros).unwrap();
        if sign { number.negate() } else { number }
    }

    /// Compares with the arithmetic of Rust for numbers of many sizes.
    #[test]
    fn integers_agree_with_i128() {
        let mut state = 1_u64;
        let mut next = || {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (state >> 1).cast_signed() >> (state >> 58) << (state & 1)
        };
        let show = |value: i128| value.to_string();
        for _ in 0..2000 {
            let (a, b) = (next(), next().wrapping_neg());
            let (x, y) = (Number::from(a), Number::from(b));
            let (a, b) = (i128::from(a), i128::from(b));
            assert_eq!(x.add(&y).unwrap().to_string(), show(a + b));
            assert_eq!(x.subtract(&y).unwrap().to_string(), show(a - b));
            let product = x.multiply(&y).unwrap();
            assert_eq!(product.to_string(), show(a * b));
            assert_eq!(x.cmp(&y), a.cmp(&b));
            let shift = (a & 63) as usize;
            assert_eq!(
                product.shift_right(shift).to_string(),
                show((a * b) >> shift)
            );
            assert_eq!(x.shift_left(shift).to_string(), show(a << shift));
            assert_eq!(x.combine(BitOp::And, &y).to_string(), show(a & b));
            assert_eq!(x.combine(BitOp::Or, &y).to_string(), show(a | b));
            assert_eq!(x.combine(BitOp::Xor, &y).to_string(), show(a ^ b));
            assert_eq!(x.combine(BitOp::AndNot, &y).to_string(), show(a & !b));
            assert_eq!(product.low_bits(), (a * b) as i64);
            if b != 0 {
                let (quotient, rest) = product.add(&x).unwrap().divide_integers(&y);
                assert_eq!(quotient.to_string(), show((a * b + a) / b));
                assert_eq!(rest.to_string(), show((a * b + a) % b));
            }
        }
    }

    #[test]
    fn rounds_like_rust() {
        for text in [
            "0",
            "1",
            "-0.1",
            "0.3",
            "1e23",
            "8.5e22",
            "9007199254740993",
            "9007199254740995",
            "16777217",
            "16777219",
            "5e-324",
            "2.4703282292062327e-324",
            "2.4703282292062328e-324",
            "2.2250738585072011e-308",
            "2.2250738585072014e-308",
            "1.7976931348623157e308",
            "1.7976931348623159e308",
            "1e-45",
            "7.006492321624085e-46",
            "7.0064923216240856e-46",
            "1.1754943e-38",
            "3.4028235e38",
            "3.4028236e38",
            "1e-900",
            "1e900",
            "123456789.125",
        ] {
            let number = number(text);
            let double: f64 = text.parse().unwrap();
            assert_eq!(
                number.to_f64(),
                Some(double).filter(|x| x.is_finite()),
                "{text}"
            );
            let single: f32 = text.parse().unwrap();
            assert_eq!(
                number.to_f32(),
                Some(single).filter(|x| x.is_finite()),
                "{text}"
            );
            if double.is_finite() {
                assert_eq!(Number::from_f64(double).to_f64(), Some(double), "{text}");
            }
        }
    }

    #[test]
    fn fractions_are_exact() {
        let third = number("1").divide(&number("3")).unwrap();
        assert_eq!(third.multiply(&number("3")).unwrap(), number("1"));
        assert_eq!(number("0.1").add(&number("0.2")).unwrap(), number("0.3"));
        assert!(!number("2.5").is_integer());
        assert!(number("2.5e1").is_integer());
        assert!(Number::from(-1) < Number::from(0));
    }

    #[test]
    fn numbers_are_limited() {
        assert_eq!(Number::parse("1", 10, 10, 2000), None);
        assert_eq!(Number::parse("1", 10, 10, i64::MIN), None);
        assert_eq!(number("1e1200").multiply(&number("1e1200")), None);
        assert_eq!(number("0e99999999"), Number::from(0));
    }
}
