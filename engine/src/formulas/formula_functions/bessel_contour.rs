//! Integer-order contour displacement of DLMF 10.9.2 and 10.9.6.
//! Moving the Fourier contour down by i*s damps the oscillations. The vertical
//! end segments supply Y. This retains a bounded-width integral at x≈n,
//! including orders too large for recurrence. No approximation to Airy is used.
use super::distribution_bessel::integrate;
use std::f64::consts::PI;
fn sinh_minus(t: f64) -> f64 {
    if t.abs() > 1.0 {
        return t.sinh() - t;
    }
    let mut term = t * t * t / 6.0;
    let mut sum = term;
    for k in 2..=16 {
        term *= t * t / f64::from((2 * k) * (2 * k + 1));
        sum += term;
        if term.abs() <= sum.abs() * f64::EPSILON {
            break;
        }
    }
    sum
}
fn angle_minus(t: f64) -> f64 {
    if t.abs() > 1.0 {
        return t - t.sin();
    }
    let mut term = t * t * t / 6.0;
    let mut sum = term;
    for k in 2..=16 {
        term *= -t * t / f64::from((2 * k) * (2 * k + 1));
        sum += term;
        if term.abs() <= sum.abs() * f64::EPSILON {
            break;
        }
    }
    sum
}
pub(super) fn contour(x: f64, n: f64, y: bool) -> f64 {
    let transition = n.cbrt();
    let s = if x < n {
        let saddle = (n / x).acosh();
        saddle.max(1.0 / transition)
    } else {
        1.0 / (x - n).max(transition)
    };
    let a = x * s.sinh();
    let b = x * s.cosh();
    let b_minus_n = (x - n) + 2.0 * x * (s / 2.0).sinh().powi(2);
    let peak = (x - n) * s + x * sinh_minus(s);
    let scale = a.sqrt();
    if !y && peak < -750.0 {
        return 0.0;
    }
    let limit = (12.0 / scale).min(PI);
    let frequency = ((n - b).abs() / scale + b / (scale * scale * scale)).max(1.0);
    let pieces = frequency.ceil().min(256.0) as usize;
    let fourier = integrate(
        |u| {
            let theta = u / scale;
            let phase = b_minus_n * theta - b * angle_minus(theta);
            (-2.0 * a * (theta / 2.0).sin().powi(2)).exp() * if y { phase.sin() } else { phase.cos() }
        },
        0.0,
        limit * scale,
        pieces,
    ) / scale;
    if !y {
        return (peak + fourier.abs().ln() - PI.ln()).exp().copysign(fourier);
    }
    let first = integrate(
        |u| {
            let t = u * s;
            ((x - n) * t + x * sinh_minus(t)).exp()
        },
        0.0,
        1.0,
        2,
    ) * s;
    let saddle = if n > x { (n / x).acosh() } else { 0.0 };
    let width = if n > x {
        (x * saddle.sinh()).sqrt().recip().min(transition.recip())
    } else {
        1.0 / (x - n).max(transition)
    };
    let top = saddle + 48.0 * width;
    let second_peak = (n - x) * saddle - x * sinh_minus(saddle);
    let second = integrate(
        |u| {
            let t = u * width;
            ((n - x) * t - x * sinh_minus(t) - second_peak).exp()
        },
        0.0,
        top / width,
        8,
    ) * width;
    let tail_scale = 1.0 / (n + x * s.cosh());
    let tail = integrate(
        |u| {
            let t = s + u * tail_scale;
            (-n * t - x * t.sinh()).exp()
        },
        0.0,
        48.0,
        4,
    ) * tail_scale
        * if n % 2.0 == 0.0 { 1.0 } else { -1.0 };
    (peak.exp() * fourier - first - second_peak.exp() * second - tail) / PI
}
