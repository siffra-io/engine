//! Compensated evaluation of DLMF 10.19.5. The oscillatory phase may be
//! millions of radians; rounding it before sin/cos loses significant digits.
//! Error-free sums and fused-product residuals retain the low phase part.
use std::f64::consts::SQRT_2;
fn add(a: (f64, f64), b: (f64, f64)) -> (f64, f64) {
    let s = a.0 + b.0;
    let z = s - a.0;
    let e = (a.0 - (s - z)) + (b.0 - z) + a.1 + b.1;
    let hi = s + e;
    (hi, e - (hi - s))
}
fn neg(a: (f64, f64)) -> (f64, f64) {
    (-a.0, -a.1)
}
fn mul(a: (f64, f64), b: (f64, f64)) -> (f64, f64) {
    let p = a.0 * b.0;
    let e = a.0.mul_add(b.0, -p) + a.0 * b.1 + a.1 * b.0 + a.1 * b.1;
    add((p, 0.0), (e, 0.0))
}
fn div(a: (f64, f64), b: (f64, f64)) -> (f64, f64) {
    let q = a.0 / b.0;
    let r = add(a, neg(mul(b, (q, 0.0))));
    add((q, 0.0), ((r.0 + r.1) / b.0, 0.0))
}
fn sqrt(a: (f64, f64)) -> (f64, f64) {
    let q = a.0.sqrt();
    let r = add(a, neg(mul((q, 0.0), (q, 0.0))));
    add((q, 0.0), ((r.0 + r.1) / (2.0 * q), 0.0))
}
fn sin_cos(a: (f64, f64)) -> (f64, f64) {
    let (s, c) = a.0.sin_cos();
    let (sl, cl) = a.1.sin_cos();
    (s * cl + c * sl, c * cl - s * sl)
}
pub(super) fn phase(x: f64, n: f64) -> (f64, f64) {
    let delta = div((x - n, 0.0), (n, 0.0));
    let t = sqrt(mul(delta, add((2.0, 0.0), delta)));
    let (s, c) = if t.0 < 0.75 {
        let z = mul(t, t);
        let mut term = mul(t, z);
        let mut sum = div(term, (3.0, 0.0));
        for k in 2..=256 {
            term = neg(mul(term, z));
            let contribution = div(term, (f64::from(2 * k + 1), 0.0));
            sum = add(sum, contribution);
            if contribution.0.abs() < 1e-33 * sum.0.abs() {
                break;
            }
        }
        sin_cos(mul((n, 0.0), sum))
    } else {
        let r = div((n, 0.0), (x, 0.0));
        let r2 = mul(r, r);
        let h = sqrt(add((1.0, 0.0), neg(r2)));
        let mut term = r;
        let mut asin = r;
        for k in 1..=256 {
            let k = f64::from(k);
            term = mul(
                mul(term, r2),
                div(((2.0 * k - 1.0).powi(2), 0.0), (2.0 * k * (2.0 * k + 1.0), 0.0)),
            );
            asin = add(asin, term);
            if term.0.abs() < asin.0.abs() * 1e-33 {
                break;
            }
        }
        let correction = mul((n, 0.0), add(asin, neg(div(r, add((1.0, 0.0), h)))));
        let (sx, cx) = x.sin_cos();
        let (sc, cc) = sin_cos(correction);
        let (s, c) = (sx * cc + cx * sc, cx * cc - sx * sc);
        match (n % 4.0) as u32 {
            0 => (s, c),
            1 => (-c, s),
            2 => (-s, -c),
            _ => (c, -s),
        }
    };
    // xi = phase - pi/4, without rounding the large phase-minus-constant.
    ((c + s) / SQRT_2, (s - c) / SQRT_2)
}
