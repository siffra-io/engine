//! R212: normal and lognormal share one location/scale boundary.
//! Densities combine the standard-normal exponent and Jacobian before exp,
//! retaining values that would underflow before a subsequent scale division.
use super::distribution_math::{normal_cdf, normal_inv};
use crate::ErrorKind;
use std::f64::consts::PI;

pub(super) fn standardize(value: f64, mean: f64, deviation: f64) -> f64 {
    let difference = value - mean;
    if difference.is_finite() {
        difference / deviation
    } else {
        value / deviation - mean / deviation
    }
}
pub(super) fn normal(name: &str, x: f64, mean: f64, deviation: f64, cumulative: bool) -> Result<f64, ErrorKind> {
    if deviation <= 0.0 {
        return Err(ErrorKind::Num);
    }
    let logarithmic = name.starts_with("LOG");
    if name.ends_with("INV") {
        if x <= 0.0 || x >= 1.0 {
            return Err(ErrorKind::Num);
        }
        // Fused affine evaluation can be finite even if deviation*z alone
        // overflows before its opposite-sign mean is added.
        let exponent = deviation.mul_add(normal_inv(x), mean);
        return Ok(if logarithmic { exponent.exp() } else { exponent });
    }
    if logarithmic && x <= 0.0 {
        return Err(ErrorKind::Num);
    }
    let input = if logarithmic { x.ln() } else { x };
    let z = standardize(input, mean, deviation);
    Ok(if cumulative {
        normal_cdf(z)
    } else {
        let log_scale = deviation.ln() + if logarithmic { x.ln() } else { 0.0 };
        (-0.5 * z).mul_add(z, -0.5 * (2.0 * PI).ln() - log_scale).exp()
    })
}
