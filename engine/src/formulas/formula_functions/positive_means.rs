//! R136/R89: geometric and harmonic means of strictly positive Numbers.

use super::numeric::finish;
use super::statistics::collect;
use crate::error::EngineError;
use crate::eval::Call;
use crate::kinds::ErrorKind;
use crate::value::Value;

pub(crate) fn positive_mean(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let data = match collect(call, call.len())? {
        Ok(data) => data,
        Err(error) => return Ok(error),
    };
    if data.is_empty() {
        let kind = if call.name() == "HARMEAN" {
            ErrorKind::NotAvailable
        } else {
            ErrorKind::Num
        };
        return Ok(call.fail(kind, "no_numeric_values").into());
    }
    if data.iter().any(|&n| n <= 0.0) {
        return Ok(call.fail(ErrorKind::Num, "expected_positive_numbers").into());
    }
    let count = data.len() as f64;
    let result = if call.name() == "GEOMEAN" {
        (data.iter().map(|n| n.ln() / count).sum::<f64>()).exp()
    } else {
        let scale = data.iter().copied().fold(f64::INFINITY, f64::min);
        scale / (data.iter().map(|n| scale / n).sum::<f64>() / count)
    };
    Ok(finish(call, result))
}
