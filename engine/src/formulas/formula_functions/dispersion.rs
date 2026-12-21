//! R136/R89: deviations and population/sample variance, without cancellation.

use super::numeric::finish;
use super::statistics::collect;
use crate::error::EngineError;
use crate::eval::Call;
use crate::kinds::ErrorKind;
use crate::value::Value;

pub(crate) fn dispersion(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let data = match collect(call, call.len())? {
        Ok(data) => data,
        Err(error) => return Ok(error),
    };
    Ok(of_data(call, &data, call.name()))
}

pub(super) fn of_data(call: &Call<'_, '_>, data: &[f64], name: &str) -> Value {
    let sample = matches!(name, "VAR.S" | "STDEV.S" | "VAR" | "STDEV");
    let minimum = if sample { 2 } else { 1 };
    if data.len() < minimum {
        let kind = if matches!(name, "AVEDEV" | "DEVSQ") {
            ErrorKind::Num
        } else {
            ErrorKind::Div0
        };
        return call.fail(kind, "insufficient_numeric_values").into();
    }
    // Shift first so nearby large Numbers retain their small differences.
    // If opposite extremes overflow that difference, use zero as the origin.
    let origin = if data.iter().all(|n| (n - data[0]).is_finite()) {
        data[0]
    } else {
        0.0
    };
    let scale = data.iter().map(|n| (n - origin).abs()).fold(0.0, f64::max);
    if scale == 0.0 {
        return Value::number(0.0);
    }
    let count = data.len() as f64;
    let mean = data.iter().map(|n| (n - origin) / scale).sum::<f64>() / count;
    let deviations = data.iter().map(|n| (n - origin) / scale - mean);
    let result = if name == "AVEDEV" {
        deviations.map(f64::abs).sum::<f64>() / count * scale
    } else {
        let squared = deviations.map(|n| n * n).sum::<f64>();
        let divisor = if name == "DEVSQ" {
            1.0
        } else {
            count - f64::from(sample)
        };
        let variance = squared / divisor;
        if name.starts_with("STDEV") {
            variance.sqrt() * scale
        } else {
            (variance * scale) * scale
        }
    };
    finish(call, result)
}
