//! DLMF 8.12.3/4 and 8.12.9 (Temme uniform incomplete-gamma expansion).
//! Coefficients near lambda=1 are derived from the defining eta relation,
//! using exact rational series; no approximation is fitted to fixture values.
use super::distribution_math::{erfc, log1pmx};
use std::f64::consts::{PI, SQRT_2};
pub(super) fn tails(a: f64, x: f64) -> (f64, f64) {
    let d = (x - a) / a;
    let eta = (-2.0 * log1pmx(d)).sqrt().copysign(d);
    let z = eta * a.sqrt();
    let (c0, c1) = if d.abs() < 0.01 {
        let c0 = -1.0 / 3.0
            + d * (1.0 / 12.0
                + d * (-23.0 / 540.0
                    + d * (353.0 / 12960.0
                        + d * (-589.0 / 30240.0 + d * (81083.0 / 5443200.0 + d * (-7783.0 / 653184.0))))));
        let c1 = -1.0 / 540.0
            + d * (-1.0 / 288.0 + d * (23.0 / 6048.0 + d * (-3733.0 / 1088640.0 + d * 3253.0 / 1088640.0)));
        (c0, c1)
    } else {
        (
            1.0 / d - 1.0 / eta,
            1.0 / eta.powi(3) - 1.0 / d.powi(3) - 1.0 / (d * d) - 1.0 / (12.0 * d),
        )
    };
    let correction = (-0.5 * z * z).exp() / (2.0 * PI * a).sqrt() * (c0 + c1 / a);
    (
        (0.5 * erfc(-z / SQRT_2) - correction).clamp(0.0, 1.0),
        (0.5 * erfc(z / SQRT_2) + correction).clamp(0.0, 1.0),
    )
}
