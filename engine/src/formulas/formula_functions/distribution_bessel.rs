//! R212 integer-order Bessel kernels, original implementations of DLMF
//! 10.2.2, 10.9.2/6, 10.32.9, 10.17 and 10.29 recurrences.
//! <https://dlmf.nist.gov/10.9> <https://dlmf.nist.gov/10.32>
//! Quadrature nodes/weights are mathematical constants (Gauss-Legendre 16).
use super::distribution_math::ln_gamma;
use std::f64::consts::PI;
// The standard-library constant is unstable on the local Rust 1.95 toolchain.
#[allow(clippy::approx_constant)]
const EULER_GAMMA: f64 = 0.5772156649015329;
const NODES: [f64; 8] = [
    0.09501250983763744,
    0.2816035507792589,
    0.4580167776572274,
    0.6178762444026438,
    0.755404408355003,
    0.8656312023878318,
    0.9445750230732326,
    0.9894009349916499,
];
const WEIGHTS: [f64; 8] = [
    0.1894506104550685,
    0.1826034150449236,
    0.16915651939500254,
    0.14959598881657674,
    0.12462897125553387,
    0.09515851168249278,
    0.06225352393864789,
    0.027152459411754095,
];
pub(super) fn integrate(f: impl Fn(f64) -> f64, a: f64, b: f64, initial: usize) -> f64 {
    let mut previous = f64::NAN;
    let mut pieces = initial;
    for _ in 0..10 {
        let width = (b - a) / pieces as f64;
        let mut sum = 0.0;
        let mut comp = 0.0;
        for j in 0..pieces {
            let mid = a + (j as f64 + 0.5) * width;
            let mut local = 0.0;
            for i in 0..8 {
                let d = width * 0.5 * NODES[i];
                local += WEIGHTS[i] * (f(mid - d) + f(mid + d));
            }
            let y = local - comp;
            let t = sum + y;
            comp = (t - sum) - y;
            sum = t;
        }
        let result = sum * width * 0.5;
        if (result - previous).abs() <= 4e-15 * result.abs().max(1e-300) {
            return result;
        }
        previous = result;
        pieces *= 2;
    }
    f64::NAN
}
fn series(x: f64, n: f64, modified: bool) -> f64 {
    if x == 0.0 {
        return f64::from(n == 0.0);
    }
    let mut term = 1.0;
    let mut sum = 1.0;
    let mut compensation = 0.0;
    for k in 1..100000 {
        let k = f64::from(k);
        term *= (if modified { 1.0 } else { -1.0 }) * (x / 2.0) / (n + k) * (x / 2.0) / k;
        let y = term - compensation;
        let t = sum + y;
        compensation = (t - sum) - y;
        sum = t;
        if term.abs() <= sum.abs() * f64::EPSILON {
            return (n * (x.ln() - std::f64::consts::LN_2) - ln_gamma(n + 1.0) + sum.abs().ln())
                .exp()
                .copysign(sum);
        }
        if !sum.is_finite() {
            return f64::INFINITY;
        }
    }
    f64::NAN
}
fn j_base(x: f64, n: usize) -> f64 {
    if x >= 32.0 {
        return super::bessel_asymptotic::large_argument(x, n as f64, "BESSELJ");
    }
    if x < 6.0 {
        return series(x, n as f64, false);
    }
    integrate(
        |t| ((n as f64) * t - x * t.sin()).cos(),
        0.0,
        PI,
        ((x / 8.0).ceil() as usize).max(1),
    ) / PI
}
fn j(x: f64, n: usize) -> f64 {
    if x == 0.0 {
        return f64::from(n == 0);
    }
    if n < 2 {
        return j_base(x, n);
    }
    if x < 6.0 || (x / 2.0) * (x / 2.0) < n as f64 {
        return series(x, n as f64, false);
    }
    if (n as f64) < x {
        let mut a = j_base(x, 0);
        let mut b = j_base(x, 1);
        for k in 1..n {
            let next = 2.0 * k as f64 / x * b - a;
            a = b;
            b = next;
        }
        return b;
    }
    // Miller downward recurrence, normalized by J0 + 2*(J2+J4+...)=1.
    let m = n + (40.0 * n as f64).sqrt().ceil() as usize + 40;
    let mut a = 0.0;
    let mut b = 1.0;
    let mut total = 0.0;
    let mut result = 0.0;
    for k in (1..=m).rev() {
        let next = 2.0 * k as f64 / x * b - a;
        a = b;
        b = next;
        if b.abs() > 1e200 {
            a *= 1e-200;
            b *= 1e-200;
            total *= 1e-200;
            result *= 1e-200;
        }
        if k - 1 == n {
            result = b;
        }
        if (k - 1) % 2 == 0 {
            total += if k == 1 { b } else { 2.0 * b };
        }
    }
    result / total
}
fn log_cosh(t: f64) -> f64 {
    let a = t.abs();
    a + (-2.0 * a).exp().ln_1p() - 2.0_f64.ln()
}
fn k_base(x: f64, n: usize) -> f64 {
    if x < 1e-8 {
        return if n == 0 {
            -x.ln() + std::f64::consts::LN_2 - EULER_GAMMA
        } else {
            x.recip()
        };
    }
    let limit = (1500.0_f64.ln() - x.ln()).max(0.0) + 2.0;
    integrate(
        |t| (-x * t.cosh() + log_cosh(n as f64 * t)).exp(),
        0.0,
        limit,
        ((limit / 2.0).ceil() as usize).max(1),
    )
}
fn y_base(x: f64, n: usize) -> f64 {
    if x < 1e-8 {
        return if n == 0 {
            2.0 / PI * (x.ln() - std::f64::consts::LN_2 + EULER_GAMMA)
        } else {
            -(2.0 / PI) / x
        };
    }
    if x >= 32.0 {
        return super::bessel_asymptotic::large_argument(x, n as f64, "BESSELY");
    }
    let first = integrate(
        |t| (x * t.sin() - n as f64 * t).sin(),
        0.0,
        PI,
        ((x / 8.0).ceil() as usize).max(1),
    );
    let limit = (1500.0_f64.ln() - x.ln()).max(0.0) + 2.0;
    let second = integrate(
        |t| {
            let e = (-x * t.sinh()).exp();
            if n == 0 { 2.0 * e } else { e * 2.0 * t.sinh() }
        },
        0.0,
        limit,
        ((limit / 2.0).ceil() as usize).max(1),
    );
    (first - second) / PI
}
pub(super) fn bessel(name: &str, x: f64, order: f64) -> f64 {
    let n = order.trunc();
    if order < 0.0 || (matches!(name, "BESSELK" | "BESSELY") && x <= 0.0) {
        return f64::NAN;
    }
    let negative = x < 0.0 && n % 2.0 == 1.0;
    let x = x.abs();
    let sign = if negative { -1.0 } else { 1.0 };
    if x == 0.0 {
        return if matches!(name, "BESSELI" | "BESSELJ") {
            f64::from(n == 0.0)
        } else {
            f64::NAN
        };
    }
    if x >= 32.0 && x > 0.5 * n.max(1.0) * n.max(1.0) {
        return sign * super::bessel_asymptotic::large_argument(x, n, name);
    }
    if n >= 32.0 && !(n / x).is_finite() {
        return if name == "BESSELJ" {
            0.0
        } else if name == "BESSELY" {
            f64::NEG_INFINITY
        } else {
            super::bessel_asymptotic::modified(x, n, name == "BESSELK")
        };
    }
    if n >= 32.0 {
        if matches!(name, "BESSELI" | "BESSELK") {
            return sign * super::bessel_asymptotic::modified(x, n, name == "BESSELK");
        }
        if x > n + 64.0 * n.cbrt() {
            return sign * super::bessel_asymptotic::oscillatory(x, n, name == "BESSELY");
        }
        return sign * super::bessel_contour::contour(x, n, name == "BESSELY");
    }
    if name == "BESSELI" {
        return series(x, n, true) * sign;
    }
    if name == "BESSELJ" {
        return j(x, n as usize) * sign;
    }
    let n = n as usize;
    let modified = name == "BESSELK";
    let base = |n| if modified { k_base(x, n) } else { y_base(x, n) };
    let mut a = base(0);
    if n == 0 {
        return a;
    }
    let mut b = base(1);
    for order in 1..n {
        let next = 2.0 * order as f64 / x * b + if modified { a } else { -a };
        a = b;
        b = next;
        if !b.is_finite() {
            break;
        }
    }
    b
}
