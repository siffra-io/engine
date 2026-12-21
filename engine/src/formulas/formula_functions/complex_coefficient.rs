//! R215: each Cartesian coefficient keeps its own exponent until output.
//! Original implementation of TwoSum/TwoProductFMA error-free transforms:
//! Ogita/Rump/Oishi (2005), <https://doi.org/10.1137/030601818>, section 3.
use super::complex_rounding::subnormal;

/// 2^28: far beyond any exponent a reduction of finite inputs can return from.
const WIDE_LIMIT: i32 = 1 << 28;

#[derive(Clone, Copy)]
pub(super) struct ComplexCoefficient {
    high: f64,
    low: f64,
    exponent: i32,
    factors: [f64; 4],
}

impl ComplexCoefficient {
    fn product(a: f64, b: f64, offset: i32) -> Self {
        let (a, ae) = parts(a);
        let (b, be) = parts(b);
        let high = a * b;
        Self {
            high,
            low: a.mul_add(b, -high),
            exponent: ae + be + offset,
            factors: [0.0; 4],
        }
    }

    /// a*b+c*d, without rounding either unscaled product to zero or infinity.
    pub(super) fn dot(a: f64, b: f64, c: f64, d: f64) -> Self {
        Self::combine(Self::product(a, b, 0), Self::product(c, d, 0), [a, b, c, d])
    }

    /// A finite f64 as a coefficient, the first factor of a running product.
    pub(super) fn exact(value: f64) -> Self {
        let (high, exponent) = parts(value);
        Self {
            high,
            low: 0.0,
            exponent,
            factors: [0.0; 4],
        }
    }

    /// a*b+c*d over rounded coefficients that each keep their own exponent, so
    /// a running product can leave the binary64 range and come back (R215).
    pub(super) fn wide_dot(a: Self, b: Self, c: Self, d: Self) -> Self {
        let mut result = Self::combine(
            Self::product(a.high, b.high, a.exponent + b.exponent),
            Self::product(c.high, d.high, c.exponent + d.exponent),
            [0.0; 4],
        );
        // Far past any value that can still return to the binary64 range, the
        // exponent saturates, so a long reduction never overflows i32.
        result.exponent = result.exponent.clamp(-WIDE_LIMIT, WIDE_LIMIT);
        result
    }

    pub(super) fn negate(self) -> Self {
        Self {
            high: -self.high,
            low: -self.low,
            ..self
        }
    }

    /// Zero, or a value whose binary64 rounding is neither subnormal nor infinite.
    pub(super) fn normal(self) -> bool {
        self.high == 0.0 || (-1022..=1023).contains(&self.exponent)
    }

    /// The binary64 value, rounded once (infinite past the range).
    pub(super) fn rounded(self) -> f64 {
        rounded(self.high, self.low, self.exponent)
    }

    fn combine(a: Self, b: Self, factors: [f64; 4]) -> Self {
        let exponent = if a.high == 0.0 {
            b.exponent
        } else if b.high == 0.0 {
            a.exponent
        } else {
            a.exponent.max(b.exponent)
        };
        let (high, error) = two_sum(
            scale(a.high, a.exponent - exponent),
            scale(b.high, b.exponent - exponent),
        );
        let (low, tail) = two_sum(scale(a.low, a.exponent - exponent), scale(b.low, b.exponent - exponent));
        let (error, remaining) = two_sum(error, low);
        let (high, error) = two_sum(high, error);
        let (high, low) = two_sum(high, error + (tail + remaining));
        let (high, adjustment) = parts(high);
        Self {
            high,
            low: scale(low, -adjustment),
            exponent: exponent + adjustment,
            factors,
        }
    }

    pub(super) fn divide(self, divisor: Self) -> f64 {
        if divisor.high == 0.0 {
            return f64::NAN;
        }
        if self.high == 0.0 {
            return 0.0;
        }
        let quotient = self.high / divisor.high;
        // One residual correction uses the retained product/sum errors. The
        // component exponents are not applied until both mantissas are divided.
        let remainder = (-quotient).mul_add(divisor.high, self.high) + self.low - quotient * divisor.low;
        let (high, low) = two_sum(quotient, remainder / divisor.high);
        let estimate = rounded(high, low, self.exponent - divisor.exponent);
        if estimate.abs() <= f64::MIN_POSITIVE {
            subnormal(estimate, self.factors, divisor.factors, high.is_sign_negative())
        } else {
            estimate
        }
    }

    pub(super) fn value(self) -> f64 {
        let estimate = rounded(self.high, self.low, self.exponent);
        if estimate.abs() <= f64::MIN_POSITIVE && self.high != 0.0 {
            subnormal(
                estimate,
                self.factors,
                [1.0, 1.0, 0.0, 0.0],
                self.high.is_sign_negative(),
            )
        } else {
            estimate
        }
    }
}

fn rounded(high: f64, low: f64, exponent: i32) -> f64 {
    if high == 0.0 {
        return 0.0;
    }
    let (_, adjustment) = parts(high);
    if adjustment + exponent >= -1022 {
        return scale(high, exponent);
    }
    // Subnormal output has an integer count of 2^-1074 units. Preserve
    // the residual's direction at a half-unit, avoiding double rounding.
    let units = scale(high.abs(), exponent + 1074);
    let rounded = if units.fract() == 0.5 && low != 0.0 {
        if low.is_sign_negative() == high.is_sign_negative() {
            units.ceil()
        } else {
            units.floor()
        }
    } else {
        units.round_ties_even()
    };
    (rounded * f64::from_bits(1)).copysign(high)
}

fn two_sum(a: f64, b: f64) -> (f64, f64) {
    let sum = a + b;
    let b_part = sum - a;
    (sum, (a - (sum - b_part)) + (b - b_part))
}

/// Signed mantissa in [1,2), and its exact binary exponent (zero stays zero).
fn parts(value: f64) -> (f64, i32) {
    if value == 0.0 {
        return (value, 0);
    }
    let bits = value.to_bits();
    let exponent = ((bits >> 52) & 0x7ff) as i32;
    if exponent == 0 {
        let (mantissa, exponent) = parts(value * power_of_two(54));
        return (mantissa, exponent - 54);
    }
    (
        f64::from_bits((bits & 0x800f_ffff_ffff_ffff) | (1023_u64 << 52)),
        exponent - 1023,
    )
}

fn power_of_two(exponent: i32) -> f64 {
    f64::from_bits(((exponent + 1023) as u64) << 52)
}

/// Exact power-of-two scaling, rounded once when its final value is subnormal.
fn scale(value: f64, adjustment: i32) -> f64 {
    if value == 0.0 {
        return value;
    }
    let (mantissa, exponent) = parts(value);
    let exponent = exponent + adjustment;
    if exponent > 1023 {
        return f64::INFINITY.copysign(value);
    }
    if exponent >= -1022 {
        return mantissa * power_of_two(exponent);
    }
    if exponent < -1075 {
        return 0.0_f64.copysign(value);
    }
    let significand = (mantissa.to_bits() & 0x000f_ffff_ffff_ffff) | (1_u64 << 52);
    let shift = (-1022 - exponent) as u32;
    let mut rounded = significand >> shift;
    let lost = significand & ((1_u64 << shift) - 1);
    let halfway = 1_u64 << (shift - 1);
    if lost > halfway || (lost == halfway && rounded & 1 != 0) {
        rounded += 1;
    }
    f64::from_bits(rounded).copysign(value)
}
