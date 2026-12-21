//! Direct central probabilities and logarithmic tails used by inverse solvers.
//! DLMF 7.12.1 (erfc asymptotic) and 8.17 (Student t / incomplete beta).
use super::distribution_math::{beta_i, ln_beta, normal_sf, t_sf};
use std::f64::consts::PI;
pub(super) fn normal_log_sf(x: f64) -> f64 {
    if x < 12.0 {
        return normal_sf(x).ln();
    }
    let mut term = 1.0;
    let mut sum = 1.0;
    for n in 1..=256 {
        let next = -term * f64::from(2 * n - 1) / (x * x);
        if next.abs() > term.abs() {
            break;
        }
        term = next;
        sum += term;
        if term.abs() < sum.abs() * f64::EPSILON {
            break;
        }
    }
    -0.5 * x * x - x.ln() - 0.5 * (2.0 * PI).ln() + sum.ln()
}
/// From this many degrees of freedom the t law is read through its normal
/// limit; the incomplete beta at shape df/2 loses about eps*df there.
const LARGE_DF: f64 = 1e5;
/// Hill's normalizing deviate for large df (Algorithm 395, CACM 13, 1970):
/// P(T > x) = P(Z > y). Its truncation error is below 1e-18 from df = 1e5.
pub(super) fn t_normal(x: f64, df: f64) -> Option<f64> {
    if df < LARGE_DF {
        return None;
    }
    let a = df - 0.5;
    let b = 48.0 * a * a;
    let w = a * (x * x / df).ln_1p();
    // Past y = 40 every normal tail here is zero; the correction is 1 - 1e-7.
    let y = if w > 1600.0 {
        w.sqrt()
    } else {
        (((((-0.4 * w - 3.3) * w - 24.0) * w - 85.5) / (0.8 * w * w + 100.0 + b) + w + 3.0) / b + 1.0) * w.sqrt()
    };
    Some(y.copysign(x))
}
/// The t density for large df: Gamma(a + 1/2) / (Gamma(a) sqrt(a)) by its
/// series in 1/a, a = df/2, so no log-gamma terms of size df cancel.
pub(super) fn t_pdf_large(x: f64, df: f64) -> Option<f64> {
    if df < LARGE_DF {
        return None;
    }
    let a = df / 2.0;
    let ratio = -1.0 / (8.0 * a) + 1.0 / (192.0 * a * a * a);
    Some((ratio - (a + 0.5) * (x * x / df).ln_1p()).exp() / (2.0 * PI).sqrt())
}
pub(super) fn t_center(x: f64, df: f64) -> f64 {
    if x == 0.0 {
        return 0.0;
    }
    if let Some(y) = t_normal(x, df) {
        return super::distribution_math::erf(y / std::f64::consts::SQRT_2);
    }
    let ratio = x / df.sqrt();
    if ratio.abs() < 1e-8 {
        return (x.abs().ln() + 2.0_f64.ln() - 0.5 * df.ln() - ln_beta(0.5, df / 2.0))
            .exp()
            .copysign(x);
    }
    let u = ratio * ratio;
    beta_i(0.5, df / 2.0, u / (1.0 + u)).copysign(x)
}
pub(super) fn t_log_sf(x: f64, df: f64) -> f64 {
    if let Some(y) = t_normal(x, df) {
        return normal_log_sf(y);
    }
    let log_ratio = x.ln() - 0.5 * df.ln();
    if log_ratio > 1e8_f64.ln() {
        let a = df / 2.0;
        return -2.0_f64.ln() - 2.0 * a * log_ratio - a.ln() - ln_beta(a, 0.5);
    }
    t_sf(x, df).ln()
}
