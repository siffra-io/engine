//! DLMF 10.17, 10.19, 10.40, 10.41. Original asymptotic expansions;
//! coefficients of Debye polynomials are generated from 10.41.9, not tables.
use std::f64::consts::{PI, SQRT_2};
fn next_polynomial(p: &[f64]) -> Vec<f64> {
    let mut q = vec![0.0; p.len() + 3];
    for (j, &c) in p.iter().enumerate() {
        let j = j as f64;
        let i = j as usize;
        q[i + 1] += c * (j / 2.0 + 1.0 / (8.0 * (j + 1.0)));
        q[i + 3] -= c * (j / 2.0 + 5.0 / (8.0 * (j + 3.0)));
    }
    q
}
fn debye(p: f64, n: f64, alternating: bool, imaginary: bool) -> (f64, f64) {
    let mut coefficients = vec![1.0];
    let mut even = 1.0;
    let mut odd = 0.0;
    let mut scale = 1.0;
    let mut previous = f64::INFINITY;
    for k in 1..=16 {
        coefficients = next_polynomial(&coefficients);
        scale /= n;
        let value = coefficients
            .iter()
            .enumerate()
            .map(|(j, c)| c * p.powi(j as i32) * if imaginary && j % 4 >= 2 { -1.0 } else { 1.0 })
            .sum::<f64>()
            * scale
            * if alternating && k % 2 == 1 { -1.0 } else { 1.0 };
        if value.abs() > previous {
            return (f64::NAN, f64::NAN);
        }
        previous = value.abs();
        if imaginary && k % 2 == 1 {
            odd += value;
        } else {
            even += value;
        }
        if k > 3 && value.abs() < f64::EPSILON * even.abs() {
            return (even, odd);
        }
    }
    (even, odd)
}
pub(super) fn modified(x: f64, n: f64, k: bool) -> f64 {
    let h = x.hypot(n);
    let eta = h + n * (x.ln() - h.ln() - (n / h).ln_1p());
    let p = n / h;
    let (sum, _) = debye(p, n, k, false);
    let log = if k {
        -eta + 0.5 * (PI / 2.0).ln() - 0.5 * h.ln()
    } else {
        eta - 0.5 * (2.0 * PI).ln() - 0.5 * h.ln()
    };
    (log + sum.ln()).exp()
}
pub(super) fn oscillatory(x: f64, n: f64, y: bool) -> f64 {
    let ratio = n / x;
    let root = (1.0 - ratio * ratio).sqrt();
    let h = x * root;
    let (cos, sin) = super::bessel_phase::phase(x, n);
    let (even, odd) = debye(n / h, n, false, true);
    let amp = (2.0 / PI).sqrt() / h.sqrt();
    amp * if y {
        sin * even - cos * odd
    } else {
        cos * even + sin * odd
    }
}
pub(super) fn large_argument(x: f64, n: f64, name: &str) -> f64 {
    let mut term = 1.0;
    let mut p = 1.0;
    let mut q = 0.0;
    let mut sum = 1.0;
    let mu = 4.0 * n * n;
    for j in 1..=100 {
        let jf = f64::from(j);
        let next = term * (mu - (2.0 * jf - 1.0).powi(2)) / (8.0 * jf * x);
        if next.abs() > term.abs() {
            return f64::NAN;
        }
        term = next;
        if name == "BESSELK" {
            sum += term;
        } else if name == "BESSELI" {
            sum += if j % 2 == 0 { term } else { -term };
        } else if j % 2 == 0 {
            p += if j % 4 == 0 { term } else { -term };
        } else {
            q += if j % 4 == 1 { term } else { -term };
        }
        if term.abs() < f64::EPSILON {
            break;
        }
    }
    if name == "BESSELI" {
        return (x - 0.5 * x.ln() - 0.5 * (2.0 * PI).ln() + sum.ln()).exp();
    }
    if name == "BESSELK" {
        return (-x - 0.5 * x.ln() + 0.5 * (PI / 2.0).ln() + sum.ln()).exp();
    }
    let (s, c) = x.sin_cos();
    let (cos, sin) = match (n % 4.0) as u32 {
        0 => ((c + s) / SQRT_2, (s - c) / SQRT_2),
        1 => ((s - c) / SQRT_2, (-c - s) / SQRT_2),
        2 => ((-c - s) / SQRT_2, (c - s) / SQRT_2),
        _ => ((c - s) / SQRT_2, (c + s) / SQRT_2),
    };
    (2.0 / PI).sqrt() / x.sqrt()
        * if name == "BESSELY" {
            sin * p + cos * q
        } else {
            cos * p - sin * q
        }
}
