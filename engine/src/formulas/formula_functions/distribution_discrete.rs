//! R212 discrete probability laws. DLMF 8.17.5 (binomial/beta), 8.4.8
//! (Poisson/gamma), and 26.3 (binomial coefficients), independently implemented.
use super::distribution_math::*;
use crate::ErrorKind;
fn invalid() -> Result<f64, ErrorKind> {
    Err(ErrorKind::Num)
}
pub(super) fn choose_log(n: f64, k: f64) -> f64 {
    let k = k.min(n - k);
    if k == 0.0 {
        return 0.0;
    }
    if k < 100.0 {
        return (1..=k as u32)
            .map(|i| ((n - k + f64::from(i)) / f64::from(i)).ln())
            .sum();
    }
    -ln_beta(k + 1.0, n - k + 1.0) - (n + 1.0).ln()
}
fn binom_mass(k: f64, n: f64, p: f64) -> f64 {
    if p == 0.0 {
        return f64::from(k == 0.0);
    }
    if p == 1.0 {
        return f64::from(k == n);
    }
    let rest = n - k;
    if k >= 16.0 && rest >= 16.0 {
        // Loader's saddle-point form: Stirling errors and deviances, with the
        // mean offset n p - k rounded once (n q - (n - k) is its negation).
        let offset = n.mul_add(p, -k);
        let exponent =
            stirling(n) - stirling(k) - stirling(rest) - bd0(k, n * p, offset) - bd0(rest, n * (1.0 - p), -offset);
        return exponent.exp() * (n / k / rest / (2.0 * std::f64::consts::PI)).sqrt();
    }
    (choose_log(n, k) + k * p.ln() + (n - k) * (-p).ln_1p()).exp()
}
fn binom_cdf(k: f64, n: f64, p: f64) -> f64 {
    if k < 0.0 {
        return 0.0;
    }
    if k >= n || p == 0.0 {
        return 1.0;
    }
    if p == 1.0 {
        return 0.0;
    }
    beta_i(n - k, k + 1.0, 1.0 - p)
}
fn binom_sf(k: f64, n: f64, p: f64) -> f64 {
    if k < 0.0 {
        return 1.0;
    }
    if k >= n || p == 0.0 {
        return 0.0;
    }
    if p == 1.0 {
        return 1.0;
    }
    beta_i(k + 1.0, n - k, p)
}
fn binom_range(low: f64, high: f64, n: f64, p: f64) -> f64 {
    if low == high {
        return binom_mass(low, n, p);
    }
    if p == 0.0 {
        return f64::from(low == 0.0);
    }
    if p == 1.0 {
        return f64::from(high == n);
    }
    // Sum from the largest term in the interval; no subtraction of nearly
    // equal CDFs and no loss of a tiny interval in a nearly-one tail.
    if high - low <= 100000.0 {
        let mode = ((n + 1.0) * p).floor().clamp(low, high);
        let peak = binom_mass(mode, n, p);
        let mut sum = 1.0;
        let mut term = 1.0;
        let mut k = mode;
        while k > low {
            term *= k / (n - k + 1.0) * (1.0 - p) / p;
            let next = k - 1.0;
            if next == k {
                return f64::NAN;
            }
            k = next;
            sum += term;
        }
        term = 1.0;
        k = mode;
        while k < high {
            term *= (n - k) / (k + 1.0) * p / (1.0 - p);
            let next = k + 1.0;
            if next == k {
                return f64::NAN;
            }
            k = next;
            sum += term;
        }
        return (peak * sum).clamp(0.0, 1.0);
    }
    let (first, second) = if low > n * p {
        (binom_sf(low - 1.0, n, p), binom_sf(high, n, p))
    } else {
        (binom_cdf(high, n, p), binom_cdf(low - 1.0, n, p))
    };
    // f64::max discards NaN, so validate each numerical tail before clamping.
    if !first.is_finite() || !second.is_finite() {
        return f64::NAN;
    }
    (first - second).max(0.0)
}
pub(super) fn calculate(name: &str, v: &[f64], c: bool) -> Result<f64, ErrorKind> {
    if v[0] < 0.0 {
        return invalid();
    }
    let x = v[0].trunc();
    let a = v[1];
    let b = *v.get(2).unwrap_or(&0.0);
    let answer = match name {
        "BINOM.DIST" => {
            let n = a.trunc();
            if a < 0.0 || x < 0.0 || x > n || !(0.0..=1.0).contains(&b) {
                return invalid();
            }
            if c { binom_cdf(x, n, b) } else { binom_mass(x, n, b) }
        }
        "BINOM.DIST.RANGE" => {
            let n = x;
            let p = a;
            if b < 0.0 || v.get(3).is_some_and(|upper| *upper < 0.0) {
                return invalid();
            }
            let low = b.trunc();
            let high = v.get(3).copied().unwrap_or(low).trunc();
            if n < 0.0 || !(0.0..=1.0).contains(&p) || low < 0.0 || high < low || high > n {
                return invalid();
            }
            binom_range(low, high, n, p)
        }
        "BINOM.INV" => {
            let n = x;
            let p = a;
            let alpha = b;
            if n < 0.0 || p <= 0.0 || p >= 1.0 || alpha <= 0.0 || alpha >= 1.0 {
                return invalid();
            }
            let mut low = -1.0;
            let mut high = n;
            while high - low > 1.0 {
                let mid = (low + (high - low) / 2.0).floor();
                if mid == low || mid == high {
                    break;
                }
                let probability = if alpha > 0.5 {
                    binom_sf(mid, n, p)
                } else {
                    binom_cdf(mid, n, p)
                };
                if !probability.is_finite() {
                    return Ok(f64::NAN);
                }
                if if alpha > 0.5 {
                    probability <= 1.0 - alpha
                } else {
                    probability >= alpha
                } {
                    high = mid;
                } else {
                    low = mid;
                }
            }
            high
        }
        "POISSON.DIST" => {
            if x < 0.0 || a < 0.0 {
                return invalid();
            }
            if a == 0.0 {
                1.0_f64.min(f64::from(c || x == 0.0))
            } else if c {
                gamma_q(x + 1.0, a)
            } else if x >= 16.0 {
                // a^x e^-a / x! = (a^x e^-a / Gamma(x)) / x, in saddle-point form.
                gamma_front(x, a) / x
            } else {
                (-a + x * a.ln() - ln_gamma(x + 1.0)).exp()
            }
        }
        "NEGBINOM.DIST" => {
            let r = a.trunc();
            if x < 0.0 || r < 1.0 || !(0.0..=1.0).contains(&b) {
                return invalid();
            }
            if b == 0.0 {
                0.0
            } else if b == 1.0 {
                f64::from(c || x == 0.0)
            } else if c {
                beta_i(r, x + 1.0, b)
            } else if r >= 16.0 && x >= 16.0 {
                // C(x+r-1, x) p^r q^x = r/(x+r) C(x+r, r) p^r q^x: a binomial
                // mass of r successes in x + r, in its saddle-point form.
                r / (x + r) * binom_mass(r, x + r, b)
            } else {
                (choose_log(x + r - 1.0, x) + r * b.ln() + x * (-b).ln_1p()).exp()
            }
        }
        "HYPGEOM.DIST" => {
            let n = a.trunc();
            let m = b.trunc();
            let total = v[3].trunc();
            let low = (n - total + m).max(0.0);
            if v[3] < 0.0 || a < 0.0 || b < 0.0 || n > total || m > total {
                return invalid();
            }
            if x < low || x > n.min(m) {
                return Ok(if c && x >= n.min(m) { 1.0 } else { 0.0 });
            }
            let mass = |k: f64| {
                if k.min(m - k).min(n - k).min(total - m - n + k) >= 16.0 {
                    // Loader's form: three binomial masses at p = n / total,
                    // whose p^n q^(total-n) factors cancel exactly.
                    let p = n / total;
                    binom_mass(k, m, p) * binom_mass(n - k, total - m, p) / binom_mass(n, total, p)
                } else {
                    (choose_log(m, k) + choose_log(total - m, n - k) - choose_log(total, n)).exp()
                }
            };
            if c {
                if x >= n.min(m) {
                    return Ok(1.0);
                }
                let center = (((n + 1.0) / (total + 2.0)) * (m + 1.0)).floor().clamp(low, x);
                let log_peak = choose_log(m, center) + choose_log(total - m, n - center) - choose_log(total, n);
                let mut sum = 1.0;
                let mut term = 1.0;
                let mut k = center;
                let mut done = k <= low;
                for _ in 0..100000 {
                    if done {
                        break;
                    }
                    let ratio = k / (m - k + 1.0) * (total - m - n + k) / (n - k + 1.0);
                    if ratio < 0.0 {
                        return Ok(f64::NAN);
                    }
                    term *= ratio;
                    sum += term;
                    let next = k - 1.0;
                    if next == k {
                        return Ok(f64::NAN);
                    }
                    k = next;
                    done = k <= low || (ratio < 1.0 && term <= sum * f64::EPSILON);
                }
                if !done {
                    return Ok(f64::NAN);
                }
                term = 1.0;
                k = center;
                done = k >= x;
                for _ in 0..100000 {
                    if done {
                        break;
                    }
                    let ratio = (m - k) / (k + 1.0) * (n - k) / (total - m - n + k + 1.0);
                    if ratio < 0.0 {
                        return Ok(f64::NAN);
                    }
                    term *= ratio;
                    sum += term;
                    let next = k + 1.0;
                    if next == k {
                        return Ok(f64::NAN);
                    }
                    k = next;
                    done = k >= x || (ratio < 1.0 && term <= sum * f64::EPSILON);
                }
                if !done {
                    return Ok(f64::NAN);
                }
                (log_peak + sum.ln()).exp().min(1.0)
            } else {
                mass(x)
            }
        }
        _ => unreachable!("{name}"),
    };
    Ok(answer)
}
