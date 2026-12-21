//! R212 safeguarded monotone inversion of direct probability tails.
use super::distribution_math::erf;
use super::distribution_tails::{normal_log_sf, t_center, t_log_sf};

/// Monotone, positive-domain bisection. Logarithmic midpoints retain tiny
/// quantiles without an absolute tolerance; final selection minimizes residual.
pub(crate) fn inverse(p: f64, mut hi: f64, cdf: impl Fn(f64) -> f64, sf: impl Fn(f64) -> f64) -> f64 {
    if !(0.0..=1.0).contains(&p) {
        return f64::NAN;
    }
    if p == 0.0 {
        return 0.0;
    }
    if p == 1.0 {
        return f64::INFINITY;
    }
    let upper = p > 0.5;
    let target = if upper { 1.0 - p } else { p };
    let value = |x| if upper { sf(x) } else { cdf(x) };
    while if upper { value(hi) > target } else { value(hi) < target } {
        hi *= 2.0;
        if !hi.is_finite() {
            return f64::INFINITY;
        }
    }
    let mut lo = 0.0;
    for _ in 0..1200 {
        let mid = if lo > 0.0 && hi > lo * 4.0 {
            (lo.ln() * 0.5 + hi.ln() * 0.5).exp()
        } else {
            lo + (hi - lo) * 0.5
        };
        if mid == lo || mid == hi {
            break;
        }
        let v = value(mid);
        if !v.is_finite() {
            return f64::NAN;
        }
        if if upper { v > target } else { v < target } {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    if (value(lo) - target).abs() < (value(hi) - target).abs() {
        lo
    } else {
        hi
    }
}

pub(crate) fn normal_inv(p: f64) -> f64 {
    if p <= 0.0 || p >= 1.0 {
        return f64::NAN;
    }
    if p == 0.5 {
        return 0.0;
    }
    let q = p.min(1.0 - p);
    let x = if q >= 0.25 {
        inverse(
            1.0 - 2.0 * q,
            1.0,
            |x| erf(x / std::f64::consts::SQRT_2),
            |x| 1.0 - erf(x / std::f64::consts::SQRT_2),
        )
    } else {
        inverse_log(q.ln(), normal_log_sf)
    };
    x.copysign(p - 0.5)
}

pub(crate) fn t_inv(p: f64, df: f64) -> f64 {
    if p <= 0.0 || p >= 1.0 || df <= 0.0 {
        return f64::NAN;
    }
    if p == 0.5 {
        return 0.0;
    }
    let q = p.min(1.0 - p);
    let x = if q >= 0.25 {
        inverse(1.0 - 2.0 * q, 1.0, |x| t_center(x, df), |x| 1.0 - t_center(x, df))
    } else {
        inverse_log(q.ln(), |x| t_log_sf(x, df))
    };
    x.copysign(p - 0.5)
}

fn inverse_log(target: f64, log_tail: impl Fn(f64) -> f64) -> f64 {
    let mut hi = 1.0;
    while log_tail(hi) > target {
        if hi == f64::MAX {
            return f64::INFINITY;
        }
        hi = (hi * 2.0).min(f64::MAX);
    }
    let mut lo = 0.0;
    for _ in 0..1200 {
        let mid = if lo > 0.0 && hi > lo * 4.0 {
            (lo.ln() * 0.5 + hi.ln() * 0.5).exp()
        } else {
            lo + (hi - lo) * 0.5
        };
        if mid == lo || mid == hi {
            break;
        }
        let value = log_tail(mid);
        if value.is_nan() {
            return f64::NAN;
        }
        if value > target {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    if (log_tail(lo) - target).abs() < (log_tail(hi) - target).abs() {
        lo
    } else {
        hi
    }
}
