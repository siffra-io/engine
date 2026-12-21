//! Transform x, with scalar exponents and a shared coefficient sequence.
use super::numeric::{finish, number};
use super::statistics::visit_numbers;
use super::transform::transform;
use crate::{Call, EngineError, Value};

pub(crate) fn seriessum(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let input = call.value(0)?;
    if !matches!(input, Value::List(_) | Value::Array(_))
        && let Err(error) = number(call, &input, 0)
    {
        return Ok(error);
    }
    let mut exponents = [0.0; 2];
    for (offset, exponent) in exponents.iter_mut().enumerate() {
        let index = offset + 1;
        let value = call.value(index)?;
        *exponent = match number(call, &value, index) {
            Ok(n) => n,
            Err(error) => return Ok(error),
        };
    }
    let mut coefficients = Vec::new();
    if let Some(error) = visit_numbers(call, 3, &mut |run| coefficients.extend_from_slice(run))? {
        return Ok(error);
    }
    let [start, step] = exponents;
    transform(call, &input, |value| {
        let x = match number(call, value, 0) {
            Ok(n) => n,
            Err(error) => return error,
        };
        let mut total = 0.0;
        for (i, &coefficient) in coefficients.iter().enumerate() {
            let exponent = start + i as f64 * step;
            if !exponent.is_finite() || (x == 0.0 && exponent <= 0.0) {
                return finish(call, f64::NAN);
            }
            total += coefficient * x.powf(exponent);
        }
        finish(call, total)
    })
}
