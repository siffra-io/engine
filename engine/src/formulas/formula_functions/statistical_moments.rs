//! Shifted, scaled central moments preserve f64 range and nearby differences.
use super::numeric::finish;
use super::statistics::collect;
use crate::{Call, EngineError, ErrorKind, Value};

pub(super) struct Centered {
    pub origin: f64,
    pub scale: f64,
    pub mean: f64,
    pub deviations: Vec<f64>,
}

impl Centered {
    pub(super) fn new(data: &[f64]) -> Self {
        let origin = if data.iter().all(|n| (n - data[0]).is_finite()) {
            data[0]
        } else {
            0.0
        };
        let scale = data.iter().map(|n| (n - origin).abs()).fold(0.0, f64::max);
        let scale = if scale == 0.0 { 1.0 } else { scale };
        let mean = data.iter().map(|n| (n - origin) / scale).sum::<f64>() / data.len() as f64;
        Self {
            origin,
            scale,
            mean,
            deviations: data.iter().map(|n| (n - origin) / scale - mean).collect(),
        }
    }
    pub(super) fn offset(&self, value: f64) -> f64 {
        let delta = value - self.origin;
        if delta.is_finite() {
            delta / self.scale - self.mean
        } else {
            value / self.scale - self.origin / self.scale - self.mean
        }
    }
    pub(super) fn value(&self, delta: f64) -> f64 {
        let result = self.origin + (self.mean + delta) * self.scale;
        if result.is_finite() {
            result
        } else {
            (self.origin / self.scale + self.mean + delta) * self.scale
        }
    }
}

pub(crate) fn moments(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let data = match collect(call, call.len())? {
        Ok(data) => data,
        Err(error) => return Ok(error),
    };
    let n = data.len() as f64;
    if data.len() < if call.name() == "KURT" { 4 } else { 3 } {
        return Ok(call.fail(ErrorKind::Div0, "insufficient_numeric_values").into());
    }
    let centered = Centered::new(&data);
    let m2 = centered.deviations.iter().map(|n| n * n).sum::<f64>();
    if m2 == 0.0 {
        return Ok(call.fail(ErrorKind::Div0, "zero_spread").into());
    }
    let answer = match call.name() {
        "KURT" => {
            let m4 = centered.deviations.iter().map(|n| n.powi(4)).sum::<f64>();
            n * (n + 1.0) * (n - 1.0) / ((n - 2.0) * (n - 3.0)) * ((m4 / m2) / m2)
                - 3.0 * (n - 1.0).powi(2) / ((n - 2.0) * (n - 3.0))
        }
        name => {
            let m3 = centered.deviations.iter().map(|n| n.powi(3)).sum::<f64>();
            let skew = (m3 / m2) / m2.sqrt();
            if name == "SKEW.P" {
                n.sqrt() * skew
            } else {
                n * (n - 1.0).sqrt() / (n - 2.0) * skew
            }
        }
    };
    Ok(finish(call, answer))
}
