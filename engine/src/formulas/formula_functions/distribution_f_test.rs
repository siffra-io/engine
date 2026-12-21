//! R212: keep sample spreads factored until evaluating the two F tails.
//! NIST F CDF: <https://www.itl.nist.gov/div898/handbook/eda/section3/eda3665.htm>
//! Beta symmetry and small-argument expansion: <https://dlmf.nist.gov/8.17.E4>
//! and <https://dlmf.nist.gov/8.17.E7>. Original formulas, no copied implementation.
use super::distribution_math::{beta_i, ln_beta};
use super::numeric::finish;
use super::statistical_moments::Centered;
use crate::{Call, ErrorKind, Value};

fn spread(data: &[f64]) -> (f64, f64) {
    let centered = Centered::new(data);
    let ss = centered.deviations.iter().map(|v| v * v).sum::<f64>();
    (centered.scale, ss / (data.len() - 1) as f64)
}

fn survival(log_f: f64, a: f64, b: f64) -> f64 {
    // SF(F;a,b) = I_z(b/2,a/2), z = 1/(1 + a*F/b).
    let log_ratio = (a / b).ln() + log_f;
    let log_z = if log_ratio > 0.0 {
        -log_ratio - (-log_ratio).exp().ln_1p()
    } else {
        -log_ratio.exp().ln_1p()
    };
    if log_z < f64::MIN_POSITIVE.ln() {
        // I_z(c,d) = z^c/(c*B(c,d)) * (1 + O(d*z)).
        // Here d is half a sample count (bounded by usize), so for subnormal z
        // the omitted relative correction is far below binary64 precision.
        // Retaining log(z) avoids rounding/underflow before the power c >= 1/2.
        let c = b / 2.0;
        return (c * log_z - c.ln() - ln_beta(c, a / 2.0)).exp();
    }
    beta_i(b / 2.0, a / 2.0, log_z.exp())
}

pub(super) fn f_test(call: &mut Call<'_, '_>, x: &[f64], y: &[f64]) -> Value {
    if x.len() < 2 || y.len() < 2 {
        return call.fail(ErrorKind::Div0, "insufficient_numeric_values").into();
    }
    let ((sx, vx), (sy, vy)) = (spread(x), spread(y));
    if vx == 0.0 || vy == 0.0 {
        return call.fail(ErrorKind::Div0, "zero_spread").into();
    }
    let ratio = sx / sy;
    let log_scale_ratio = if ratio.is_normal() {
        ratio.ln()
    } else {
        sx.ln() - sy.ln()
    };
    let log_f = 2.0 * log_scale_ratio + (vx / vy).ln();
    let (a, b) = (x.len() as f64 - 1.0, y.len() as f64 - 1.0);
    let (cdf, sf) = (survival(-log_f, b, a), survival(log_f, a, b));
    let probability = if cdf.is_finite() && sf.is_finite() {
        2.0 * cdf.min(sf)
    } else {
        f64::NAN
    };
    finish(call, probability)
}
