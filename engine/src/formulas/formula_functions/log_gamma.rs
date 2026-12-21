//! R212 gamma function and its logarithm to full precision. Original
//! implementation of published formulas: the Taylor series of ln Gamma(1+z)
//! and ln Gamma(2+z) in zeta values (DLMF 5.7.3), recurrence 5.5.1,
//! reflection 5.5.3 and Stirling's expansion 5.11.1.
//! <https://dlmf.nist.gov/{5.5>,5.7,5.11}
use super::distribution_math::stirling;
use std::f64::consts::{EULER_GAMMA as EULER, PI};

/// (-1)^k (zeta(k) - 1) / k for k = 2..=30: below 4^-k / k, so 29 terms
/// reach 1e-19 of the sum for |z| <= 1/2.
const ZETA: [f64; 29] = [
    0.3224670334241132,
    -0.0673523010531981,
    0.020580808427784546,
    -0.007385551028673986,
    0.0028905103307415234,
    -0.001192753911703261,
    0.0005096695247430425,
    -0.00022315475845357939,
    9.945751278180853e-05,
    -4.492623673813314e-05,
    2.050721277567069e-05,
    -9.439488275268397e-06,
    4.374866789907488e-06,
    -2.039215753801366e-06,
    9.55141213040742e-07,
    -4.492469198764566e-07,
    2.1207184805554665e-07,
    -1.0043224823968099e-07,
    4.7698101693639804e-08,
    -2.2711094608943164e-08,
    1.0838659214896955e-08,
    -5.183475041970047e-09,
    2.4836745438024785e-09,
    -1.1921401405860912e-09,
    5.731367241678862e-10,
    -2.7595228851242334e-10,
    1.330476437424449e-10,
    -6.4229645638381e-11,
    3.1044247747322276e-11,
];
/// The part of ln Gamma(2+z) - (1-gamma) z beyond the linear term, |z| <= 1/2.
fn zeta_series(z: f64) -> f64 {
    z * z * ZETA.iter().rev().fold(0.0, |sum, c| sum * z + c)
}
/// ln Gamma(1+z) for |z| <= 1/2: -gamma z + S(z) - (ln(1+z) - z), with every
/// term but the first of order z^2, so nothing cancels near z = 0.
fn ln_gamma_1p(z: f64) -> f64 {
    -EULER * z + zeta_series(z) - super::distribution_math::log1pmx(z)
}
/// ln Gamma(x) for x in [1/2, 5/2], expanded about 1 or 2, whichever is nearer.
fn ln_gamma_near(x: f64) -> f64 {
    if x < 1.5 {
        ln_gamma_1p(x - 1.0)
    } else {
        let z = x - 2.0;
        (1.0 - EULER) * z + zeta_series(z)
    }
}
/// x in [5/2, 16) as product * y with y in [3/2, 5/2): exact subtractions,
/// at most 14 rounded products.
fn shift_down(mut x: f64) -> (f64, f64) {
    let mut product = 1.0;
    while x >= 2.5 {
        x -= 1.0;
        product *= x;
    }
    (product, x)
}
pub(crate) fn ln_gamma(x: f64) -> f64 {
    if x <= 0.0 || x.is_nan() {
        return f64::NAN;
    }
    if x == 0.5 {
        return 0.5 * PI.ln();
    }
    if x < 0.5 {
        return ln_gamma_1p(x) - x.ln();
    }
    if x <= 2.5 {
        return ln_gamma_near(x);
    }
    if x < 16.0 {
        let (product, y) = shift_down(x);
        return product.ln() + ln_gamma_near(y);
    }
    (x - 0.5) * x.ln() - x + 0.5 * (2.0 * PI).ln() + stirling(x)
}
pub(crate) fn gamma(x: f64) -> f64 {
    if x <= 0.0 {
        if x == x.trunc() {
            return f64::NAN;
        }
        // Reduce before multiplying by pi, retaining the fractional argument.
        let r = x % 2.0;
        let r = if r > 0.5 {
            1.0 - r
        } else if r < -0.5 {
            -1.0 - r
        } else {
            r
        };
        let sine = (PI * r).sin();
        let mirror = 1.0 - x;
        if mirror < 171.6 {
            return PI / (sine * gamma(mirror));
        }
        return (PI.ln() - sine.abs().ln() - ln_gamma(mirror)).exp().copysign(sine);
    }
    if x == x.trunc() && x <= 171.0 {
        return (1..x as u32).map(f64::from).product();
    }
    if x < 0.5 {
        return ln_gamma_1p(x).exp() / x;
    }
    if x <= 2.5 {
        return ln_gamma_near(x).exp();
    }
    if x < 16.0 {
        let (product, y) = shift_down(x);
        return product * ln_gamma_near(y).exp();
    }
    if x < 171.7 {
        // x^(x-1/2) e^-x sqrt(2 pi) e^stirling, the power split in two halves
        // so neither overflows: no exponential of a large logarithm.
        let half = x.powf(x / 2.0 - 0.25);
        return half * (-x).exp() * half * (2.0 * PI).sqrt() * stirling(x).exp();
    }
    f64::INFINITY
}
