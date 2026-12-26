//! Mathematical functions.

macro_rules! unary {
    ($($symbol:ident => $function:ident),* $(,)?) => {$(
        /// Implements the function of this name in `neon_abi::runtime`.
        #[unsafe(no_mangle)]
        pub extern "C" fn $symbol(value: f64) -> f64 {
            value.$function()
        }
    )*};
}

unary! {
    neon_math_sqrt => sqrt,
    neon_math_floor => floor,
    neon_math_ceil => ceil,
    neon_math_rint => round_ties_even,
    neon_math_sin => sin,
    neon_math_cos => cos,
    neon_math_tan => tan,
    neon_math_asin => asin,
    neon_math_acos => acos,
    neon_math_atan => atan,
    neon_math_exp => exp,
    neon_math_log => ln,
    neon_math_log10 => log10,
    neon_math_cbrt => cbrt,
}

/// Implements `neon_abi::runtime::MATH_ATAN2`.
#[unsafe(no_mangle)]
pub extern "C" fn neon_math_atan2(y: f64, x: f64) -> f64 {
    y.atan2(x)
}
