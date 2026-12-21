//! R212 numerical facade. Original implementations of the published DLMF formulas:
//! gamma series 8.7.3, continued fraction 8.9.2; beta fraction 8.17.22;
//! Stirling expansion 5.11.1, reflection 5.5.3; normal/erf relation 7.2.
//! <https://dlmf.nist.gov/{5.11>,8.7,8.9,8.17,7.2}
//! Mathematical formulas are used, no third-party source code is incorporated.
use std::f64::consts::{PI, SQRT_2};
const EPS: f64 = 2.0 * f64::EPSILON;
const TINY: f64 = 1e-300;

pub(crate) fn stirling(x: f64) -> f64 {
    let r = 1.0 / x;
    let z = r * r;
    r * (1.0 / 12.0
        + z * (-1.0 / 360.0
            + z * (1.0 / 1260.0 + z * (-1.0 / 1680.0 + z * (1.0 / 1188.0 + z * (-691.0 / 360360.0 + z / 156.0))))))
}
pub(crate) use super::log_gamma::{gamma, ln_gamma};
pub(crate) fn ln_beta(mut a: f64, mut b: f64) -> f64 {
    if a == 1.0 {
        return -b.ln();
    }
    if b == 1.0 {
        return -a.ln();
    }
    let mut correction = 0.0;
    while a < 16.0 {
        correction += (b / a).ln_1p();
        a += 1.0;
    }
    while b < 16.0 {
        correction += (a / b).ln_1p();
        b += 1.0;
    }
    let sum = a + b;
    -a * (b / a).ln_1p() - b * (a / b).ln_1p()
        + 0.5 * ((2.0 * PI).ln() + sum.ln() - a.ln() - b.ln())
        + stirling(a)
        + stirling(b)
        - stirling(sum)
        + correction
}
pub(super) fn log1pmx(x: f64) -> f64 {
    if x.abs() > 0.01 {
        return x.ln_1p() - x;
    }
    let mut term = -x * x / 2.0;
    let mut sum = term;
    for k in 3..=30 {
        term *= -x * f64::from(k - 1) / f64::from(k);
        sum += term;
        if term.abs() <= sum.abs() * f64::EPSILON {
            break;
        }
    }
    sum
}
/// Saddle-point deviance x ln(x/m) + m - x (Loader 2000), given m and the
/// separately rounded m - x. Near m = x the large terms never cancel; far
/// below it the ratio m/x keeps its own digits instead of 1 + (m - x)/x.
pub(super) fn bd0(x: f64, m: f64, m_minus_x: f64) -> f64 {
    let ratio = m / x;
    if ratio < 0.5 {
        x * (ratio - 1.0 - ratio.ln())
    } else {
        -x * log1pmx(m_minus_x / x)
    }
}
/// x^a (1-x)^b / B(a,b), the beta density times x(1-x).
pub(super) fn beta_front(a: f64, b: f64, x: f64) -> f64 {
    if a >= 16.0 && b >= 16.0 {
        // a ln(x/mean) - (n x - a) and its mirror, as deviances: far below the
        // mean the ratio n x / a is kept whole, not as 1 + (x - mean)/mean.
        let n = a + b;
        let offset = n.mul_add(x, -a);
        (-bd0(a, n * x, offset) - bd0(b, n * (1.0 - x), -offset) + 0.5 * (a.ln() + b.ln() - n.ln() - (2.0 * PI).ln())
            - stirling(a)
            - stirling(b)
            + stirling(n))
        .exp()
    } else if a < 16.0 && b >= 16.0 {
        mixed_front(a, b, scaled_ln(b, x, x.ln()), b * (-x).ln_1p())
    } else if b < 16.0 && a >= 16.0 {
        mixed_front(b, a, scaled_ln(a, 1.0 - x, (-x).ln_1p()), a * x.ln())
    } else {
        (a * x.ln() + b * (-x).ln_1p() - ln_beta(a, b)).exp()
    }
}
/// ln(q u), from the product while it is a normal number.
fn scaled_ln(q: f64, u: f64, ln_u: f64) -> f64 {
    let product = q * u;
    if product.is_normal() {
        product.ln()
    } else {
        q.ln() + ln_u
    }
}
/// u^p v^q / B(p,q) for p < 16 <= q, given ln(q u) and q ln v. With
/// ln Gamma(p+q) - ln Gamma(q) = p ln q + q log1pmx(p/q) + (p - 1/2) ln(1 + p/q)
/// + Stirling errors, the large p ln q never meets p ln u separately.
fn mixed_front(p: f64, q: f64, ln_qu: f64, q_ln_v: f64) -> f64 {
    let t = p / q;
    (p * ln_qu + q_ln_v - ln_gamma(p) + q * log1pmx(t) + (p - 0.5) * t.ln_1p() + stirling(p + q) - stirling(q)).exp()
}

fn nonzero(x: f64) -> f64 {
    if x.abs() < TINY { TINY.copysign(x) } else { x }
}
/// x^a e^-x / Gamma(a), the gamma density times x; saddle-point form from a = 16.
pub(super) fn gamma_front(a: f64, x: f64) -> f64 {
    if a >= 16.0 {
        (-bd0(a, x, x - a) + 0.5 * (a / (2.0 * PI)).ln() - stirling(a)).exp()
    } else {
        (a * x.ln() - x - ln_gamma(a)).exp()
    }
}
fn gamma_series(a: f64, x: f64) -> f64 {
    let mut term = 1.0 / a;
    let mut sum = term;
    for n in 1..=100000 {
        term *= x / (a + f64::from(n));
        sum += term;
        if term.abs() <= sum.abs() * EPS {
            return (sum * gamma_front(a, x)).clamp(0.0, 1.0);
        }
    }
    f64::NAN
}
fn gamma_fraction(a: f64, x: f64) -> f64 {
    let mut b = x + 1.0 - a;
    let mut c = 1.0 / TINY;
    let mut d = 1.0 / nonzero(b);
    let mut h = d;
    for n in 1..=100000 {
        let nf = f64::from(n);
        let an = nf * (a - nf);
        b += 2.0;
        d = 1.0 / nonzero(an * d + b);
        c = nonzero(b + an / c);
        let delta = d * c;
        h *= delta;
        if (delta - 1.0).abs() <= EPS {
            return (h * gamma_front(a, x)).clamp(0.0, 1.0);
        }
    }
    f64::NAN
}
pub(crate) fn gamma_p(a: f64, x: f64) -> f64 {
    if a <= 0.0 || x < 0.0 {
        return f64::NAN;
    }
    if x == 0.0 {
        return 0.0;
    }
    if x == f64::INFINITY {
        return 1.0;
    }
    if a >= 1e8 {
        return super::gamma_asymptotic::tails(a, x).0;
    }
    if x < a + 1.0 {
        gamma_series(a, x)
    } else {
        1.0 - gamma_fraction(a, x)
    }
}
pub(crate) fn gamma_q(a: f64, x: f64) -> f64 {
    if a <= 0.0 || x < 0.0 {
        return f64::NAN;
    }
    if x == 0.0 {
        return 1.0;
    }
    if x == f64::INFINITY {
        return 0.0;
    }
    if a >= 1e8 {
        return super::gamma_asymptotic::tails(a, x).1;
    }
    if x < a + 1.0 {
        1.0 - gamma_series(a, x)
    } else {
        gamma_fraction(a, x)
    }
}
fn beta_fraction(a: f64, b: f64, x: f64) -> f64 {
    let mut c = 1.0;
    let mut d = 1.0 / nonzero(1.0 - (a + b) * x / (a + 1.0));
    let mut h = d;
    for m in 1..=100000 {
        let previous = h;
        let m = f64::from(m);
        let m2 = 2.0 * m;
        for aa in [
            m * (b - m) * x / ((a + m2 - 1.0) * (a + m2)),
            -(a + m) * (a + b + m) * x / ((a + m2) * (a + m2 + 1.0)),
        ] {
            d = 1.0 / nonzero(1.0 + aa * d);
            c = nonzero(1.0 + aa / c);
            h *= d * c;
        }
        if (h - previous).abs() <= h.abs() * EPS {
            return h;
        }
    }
    f64::NAN
}
pub(crate) fn beta_i(a: f64, b: f64, x: f64) -> f64 {
    beta_tail(a, b, x, false)
}
/// I_x(a,b) for shapes given as they are (BETA.DIST): a front below the
/// smallest number is the limit 0 or 1, where a huge shape's continued
/// fraction would overflow. Shapes built from counts (binomial) keep
/// reporting the failed evaluation instead, as beta_i does.
pub(crate) fn beta_i_shapes(a: f64, b: f64, x: f64) -> f64 {
    beta_tail(a, b, x, true)
}
fn beta_tail(a: f64, b: f64, x: f64, limit: bool) -> f64 {
    if a <= 0.0 || b <= 0.0 || !(0.0..=1.0).contains(&x) {
        return f64::NAN;
    }
    if a == b && x == 0.5 {
        return 0.5;
    }
    if x == 0.0 || x == 1.0 {
        return x;
    }
    // Normalize the symmetry threshold before adding the positive controls.
    // Reflect at most once: no rounded threshold can recurse back to this call.
    let scale = (a + 1.0).max(b + 1.0);
    let left = (a + 1.0) / scale;
    let right = (b + 1.0) / scale;
    let reflected = x > left / (left + right);
    let (a, b, x) = if reflected { (b, a, 1.0 - x) } else { (a, b, x) };
    let front = beta_front(a, b, x);
    if !front.is_finite() {
        return f64::NAN;
    }
    if limit && front == 0.0 {
        return if reflected { 1.0 } else { 0.0 };
    }
    let fraction = beta_fraction(a, b, x);
    if !fraction.is_finite() {
        return f64::NAN;
    }
    let value = front * fraction / a;
    if !value.is_finite() {
        return f64::NAN;
    }
    let value = value.clamp(0.0, 1.0);
    if reflected { 1.0 - value } else { value }
}
pub(crate) fn erf(x: f64) -> f64 {
    if x.abs() < 0.5 {
        let mut term = x;
        let mut sum = x;
        for n in 1..100 {
            let n = f64::from(n);
            term *= -x * x / n * (2.0 * n - 1.0) / (2.0 * n + 1.0);
            sum += term;
            if term.abs() <= sum.abs() * f64::EPSILON {
                break;
            }
        }
        return 2.0 / PI.sqrt() * sum;
    }
    gamma_p(0.5, x * x).copysign(x)
}
pub(crate) fn erfc(x: f64) -> f64 {
    if x < 0.0 {
        2.0 - gamma_q(0.5, x * x)
    } else {
        gamma_q(0.5, x * x)
    }
}
pub(crate) fn normal_cdf(x: f64) -> f64 {
    0.5 * erfc(-x / SQRT_2)
}
pub(crate) fn normal_sf(x: f64) -> f64 {
    0.5 * erfc(x / SQRT_2)
}
pub(crate) fn normal_pdf(x: f64) -> f64 {
    (-0.5 * x * x).exp() / (2.0 * PI).sqrt()
}

pub(crate) fn t_sf(x: f64, df: f64) -> f64 {
    if df <= 0.0 {
        return f64::NAN;
    }
    if x < 0.0 {
        return 1.0 - t_sf(-x, df);
    }
    if x == 0.0 {
        return 0.5;
    }
    if let Some(y) = super::distribution_tails::t_normal(x, df) {
        return normal_sf(y);
    }
    if df == 1.0 {
        return x.recip().atan() / PI;
    }
    let ratio = x / df.sqrt();
    if ratio < 0.5 {
        let center = super::distribution_tails::t_center(x, df);
        // Match the inverse solver's central region: subtraction retains at
        // least a quarter of the probability, rather than a rounded zero tail.
        if center <= 0.5 {
            return 0.5 * (1.0 - center);
        }
    }
    if ratio > 1e8 {
        let a = df / 2.0;
        let log_z = -2.0 * ratio.ln();
        return (-2.0_f64.ln() + a * log_z - a.ln() - ln_beta(a, 0.5)).exp();
    }
    0.5 * beta_i(df / 2.0, 0.5, 1.0 / (1.0 + ratio * ratio))
}
pub(crate) fn t_cdf(x: f64, df: f64) -> f64 {
    t_sf(-x, df)
}

pub(crate) use super::distribution_quantiles::{inverse, normal_inv, t_inv};
