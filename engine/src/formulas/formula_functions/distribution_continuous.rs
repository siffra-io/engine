//! R212 continuous distribution laws, direct survival functions and quantiles.
use super::distribution_math::*;
use crate::ErrorKind;
use std::f64::consts::SQRT_2;
fn bad() -> Result<f64, ErrorKind> {
    Err(ErrorKind::Num)
}
fn prob(p: f64) -> bool {
    (0.0..=1.0).contains(&p)
}
fn strict(p: f64) -> bool {
    p > 0.0 && p < 1.0
}
pub(super) fn f_cdf(x: f64, a: f64, b: f64) -> f64 {
    f_sf(x.recip(), b, a)
}
pub(super) fn f_sf(x: f64, a: f64, b: f64) -> f64 {
    let log_ratio = (a / b).ln() + x.ln();
    let log_z = if log_ratio > 0.0 {
        -log_ratio - (-log_ratio).exp().ln_1p()
    } else {
        -log_ratio.exp().ln_1p()
    };
    if log_z < -36.0 {
        let k = b / 2.0;
        return (k * log_z - k.ln() - ln_beta(k, a / 2.0)).exp();
    }
    beta_i(b / 2.0, a / 2.0, log_z.exp())
}
pub(super) fn calculate(name: &str, v: &[f64], c: bool) -> Result<f64, ErrorKind> {
    let x = v[0];
    let a = *v.get(1).unwrap_or(&0.0);
    let b = *v.get(2).unwrap_or(&0.0);
    let answer = match name {
        "NORM.DIST" | "NORM.INV" | "LOGNORM.DIST" | "LOGNORM.INV" => {
            super::distribution_location::normal(name, x, a, b, c)?
        }
        "NORM.S.DIST" => {
            if c {
                normal_cdf(x)
            } else {
                normal_pdf(x)
            }
        }
        "NORM.S.INV" => normal_inv(x),
        "GAUSS" => 0.5 * erf(x / SQRT_2),
        "PHI" => normal_pdf(x),
        "T.DIST" | "T.DIST.RT" | "T.DIST.2T" | "T.INV" | "T.INV.2T" | "TDIST" => {
            let df = a.trunc();
            if df < 1.0 {
                return bad();
            }
            match name {
                "T.INV" => t_inv(x, df),
                "T.INV.2T" => {
                    if x <= 0.0 || x > 1.0 {
                        return bad();
                    }
                    if x == 1.0 { 0.0 } else { -t_inv(x / 2.0, df) }
                }
                "T.DIST.RT" => t_sf(x, df),
                "T.DIST.2T" | "TDIST" => {
                    if x < 0.0 {
                        return bad();
                    }
                    let tails = if name == "TDIST" { b.trunc() } else { 2.0 };
                    if tails != 1.0 && tails != 2.0 {
                        return bad();
                    }
                    tails * t_sf(x, df)
                }
                _ => {
                    if c {
                        t_cdf(x, df)
                    } else if let Some(density) = super::distribution_tails::t_pdf_large(x, df) {
                        density
                    } else {
                        (-0.5 * (df + 1.0) * (x * x / df).ln_1p() - 0.5 * df.ln() - ln_beta(0.5, df / 2.0)).exp()
                    }
                }
            }
        }
        "CHISQ.DIST" | "CHISQ.DIST.RT" | "CHISQ.INV" | "CHISQ.INV.RT" => {
            let df = a.trunc();
            if !(1.0..=1e10).contains(&df) {
                return bad();
            }
            let k = df / 2.0;
            if name.contains("INV") {
                if !prob(x) || (if name.ends_with("RT") { x == 0.0 } else { x == 1.0 }) {
                    return bad();
                }
                if name.ends_with("RT") {
                    inverse(x, k, |z| gamma_q(k, 1.0 / z), |z| gamma_p(k, 1.0 / z)).recip() * 2.0
                } else {
                    inverse(x, k, |z| gamma_p(k, z), |z| gamma_q(k, z)) * 2.0
                }
            } else {
                if x < 0.0 {
                    return bad();
                }
                if name.ends_with("RT") {
                    gamma_q(k, x / 2.0)
                } else if c {
                    gamma_p(k, x / 2.0)
                } else {
                    gamma_pdf(x, k, 2.0)
                }
            }
        }
        "F.DIST" | "F.DIST.RT" | "F.INV" | "F.INV.RT" => {
            let (a, b) = (a.trunc(), b.trunc());
            if a < 1.0 || b < 1.0 || a > 1e10 || b > 1e10 {
                return bad();
            }
            if name.contains("INV") {
                if !prob(x) || (if name.ends_with("RT") { x == 0.0 } else { x == 1.0 }) {
                    return bad();
                }
                if name.ends_with("RT") {
                    inverse(x, 1.0, |z| f_cdf(z, b, a), |z| f_sf(z, b, a)).recip()
                } else {
                    inverse(x, 1.0, |z| f_cdf(z, a, b), |z| f_sf(z, a, b))
                }
            } else {
                if x < 0.0 {
                    return bad();
                }
                if name.ends_with("RT") {
                    f_sf(x, a, b)
                } else if c {
                    f_cdf(x, a, b)
                } else if x == 0.0 {
                    if a < 2.0 {
                        return bad();
                    }
                    if a == 2.0 { 1.0 } else { 0.0 }
                } else {
                    ((a / 2.0) * (a / b).ln() + (a / 2.0 - 1.0) * x.ln()
                        - ((a + b) / 2.0) * (a * x / b).ln_1p()
                        - ln_beta(a / 2.0, b / 2.0))
                    .exp()
                }
            }
        }
        "BETA.DIST" | "BETA.INV" => {
            let offset = if name == "BETA.DIST" { 4 } else { 3 };
            let low = *v.get(offset).unwrap_or(&0.0);
            let high = *v.get(offset + 1).unwrap_or(&1.0);
            if a <= 0.0 || b <= 0.0 || low >= high {
                return bad();
            }
            if name.ends_with("INV") {
                if !strict(x) {
                    return bad();
                }
                let z = if a == b && x == 0.5 {
                    0.5
                } else {
                    inverse(x, 1.0, |z| beta_i(a, b, z), |z| beta_i(b, a, 1.0 - z))
                };
                if z == 0.0 {
                    return bad();
                }
                if (high - low).is_finite() {
                    low + (high - low) * z
                } else {
                    (1.0 - z) * low + z * high
                }
            } else {
                let width = high - low;
                let z = if width.is_finite() {
                    (x - low) / width
                } else {
                    (x / 2.0 - low / 2.0) / (high / 2.0 - low / 2.0)
                };
                if !prob(z) {
                    return bad();
                }
                if c {
                    beta_i_shapes(a, b, z)
                } else {
                    let density = beta_pdf(z, a, b);
                    if width.is_finite() {
                        density / width
                    } else {
                        density * (0.5 / (high / 2.0 - low / 2.0))
                    }
                }
            }
        }
        "GAMMA.DIST" | "GAMMA.INV" => {
            if a <= 0.0 || b <= 0.0 {
                return bad();
            }
            if name.ends_with("INV") {
                if !(0.0..1.0).contains(&x) {
                    return bad();
                }
                b * inverse(x, a, |z| gamma_p(a, z), |z| gamma_q(a, z))
            } else {
                if x < 0.0 {
                    return bad();
                }
                if c { gamma_cdf(x, a, b) } else { gamma_pdf(x, a, b) }
            }
        }
        "GAMMA" => gamma(x),
        "GAMMALN" | "GAMMALN.PRECISE" => ln_gamma(x),
        "EXPON.DIST" => {
            if x < 0.0 || a <= 0.0 {
                return bad();
            }
            if c { -(-a * x).exp_m1() } else { a * (-a * x).exp() }
        }
        "WEIBULL.DIST" => {
            if x < 0.0 || a <= 0.0 || b <= 0.0 {
                return bad();
            }
            let log_ratio = scaled_log(x, b);
            let z = (a * log_ratio).exp();
            if c {
                -(-z).exp_m1()
            } else if z.is_infinite() {
                0.0
            } else if x == 0.0 {
                if a < 1.0 {
                    return bad();
                }
                if a == 1.0 { 1.0 / b } else { 0.0 }
            } else {
                (a.ln() - b.ln() + (a - 1.0) * log_ratio - z).exp()
            }
        }
        "FISHER" => {
            if x.abs() >= 1.0 {
                return bad();
            }
            0.5 * (x.ln_1p() - (-x).ln_1p())
        }
        "FISHERINV" => x.tanh(),
        "ERF" => {
            if v.len() == 2 {
                if x > 0.0 && a > 0.0 {
                    erfc(x) - erfc(a)
                } else if x < 0.0 && a < 0.0 {
                    erfc(-a) - erfc(-x)
                } else {
                    erf(a) - erf(x)
                }
            } else {
                erf(x)
            }
        }
        "ERF.PRECISE" => erf(x),
        "ERFC" | "ERFC.PRECISE" => erfc(x),
        "CONFIDENCE.NORM" | "CONFIDENCE.T" => {
            let n = b.trunc();
            if !strict(x) || a <= 0.0 || n < 1.0 {
                return bad();
            }
            if name.ends_with(".T") && n == 1.0 {
                return Err(ErrorKind::Div0);
            }
            a / n.sqrt()
                * if name.ends_with(".T") {
                    -t_inv(x / 2.0, n - 1.0)
                } else {
                    -normal_inv(x / 2.0)
                }
        }
        _ => unreachable!("{name}"),
    };
    Ok(answer)
}
fn beta_pdf(x: f64, a: f64, b: f64) -> f64 {
    if x == 0.0 {
        return if a < 1.0 {
            f64::NAN
        } else if a == 1.0 {
            b
        } else {
            0.0
        };
    }
    if x == 1.0 {
        return if b < 1.0 {
            f64::NAN
        } else if b == 1.0 {
            a
        } else {
            0.0
        };
    }
    if a >= 16.0 && b >= 16.0 {
        return beta_front(a, b, x) / (x * (1.0 - x));
    }
    ((a - 1.0) * x.ln() + (b - 1.0) * (-x).ln_1p() - ln_beta(a, b)).exp()
}
fn gamma_pdf(x: f64, a: f64, b: f64) -> f64 {
    if x == 0.0 {
        return if a < 1.0 {
            f64::NAN
        } else if a == 1.0 {
            1.0 / b
        } else {
            0.0
        };
    }
    let y = x / b;
    if y.is_infinite() {
        return 0.0;
    }
    if a >= 16.0 {
        // y^(a-1) e^-y / (Gamma(a) b) with y = x/b, in saddle-point form.
        return gamma_front(a, y) / x;
    }
    ((a - 1.0) * scaled_log(x, b) - y - ln_gamma(a) - b.ln()).exp()
}
/// ln(x/b) for positive x and b: the quotient's own logarithm while it is a
/// normal number, else ln x - ln b, so a huge scale keeps its digits.
fn scaled_log(x: f64, b: f64) -> f64 {
    let y = x / b;
    if y.is_normal() { y.ln() } else { x.ln() - b.ln() }
}
/// P(a, x/b), with x/b below the normal numbers read through its logarithm:
/// there P = (x/b)^a / Gamma(a+1) to the last bit.
fn gamma_cdf(x: f64, a: f64, b: f64) -> f64 {
    let y = x / b;
    if x > 0.0 && y < f64::MIN_POSITIVE {
        return (a * scaled_log(x, b) - ln_gamma(a + 1.0)).exp();
    }
    gamma_p(a, y)
}
