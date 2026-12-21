//! R136 and FORMULAS.md F1/F2: typed scalar math, preserving existing errors.

use super::transform::transform;
use crate::error::EngineError;
use crate::eval::Call;
use crate::kinds::ErrorKind;
use crate::value::{Literal, Value};

pub(super) fn number(call: &Call<'_, '_>, value: &Value, argument: usize) -> Result<f64, Value> {
    match value {
        Value::Empty => Ok(0.0),
        Value::Literal(Literal::Number(n)) if n.is_finite() => Ok(*n),
        Value::Error(_) => Err(value.clone()),
        _ => Err(call
            .fail(ErrorKind::Value, "expected_number")
            .argument((argument + 1) as u32)
            .received(value)
            .with(value.clone())
            .into()),
    }
}

pub(super) fn finish(call: &Call<'_, '_>, number: f64) -> Value {
    if number.is_finite() {
        Value::number(if number == 0.0 { 0.0 } else { number })
    } else {
        call.fail(ErrorKind::Num, "numeric_domain_or_overflow").into()
    }
}

// Decimal boundary captures include both f64 neighbors of exact integers.
pub(super) fn snap_integer(number: f64) -> f64 {
    let nearest = number.round();
    if (number - nearest).abs() <= number.abs() * (4.0 * f64::EPSILON) {
        nearest
    } else {
        number
    }
}

pub(super) fn unary(call: &mut Call<'_, '_>, operation: impl Fn(f64) -> f64) -> Result<Value, EngineError> {
    let value = call.value(0)?;
    transform(call, &value, |value| match number(call, value, 0) {
        Ok(number) => finish(call, operation(number)),
        Err(error) => error,
    })
}

pub(super) fn with_settings(
    call: &mut Call<'_, '_>,
    defaults: &[f64],
    operation: impl Fn(&[f64]) -> Result<f64, ErrorKind>,
) -> Result<Value, EngineError> {
    let input = call.value(0)?;
    // Preserve a scalar first argument's error before checking later settings.
    if !matches!(input, Value::List(_) | Value::Array(_))
        && let Err(error) = number(call, &input, 0)
    {
        return Ok(error);
    }
    let mut settings = defaults.to_vec();
    for (index, setting) in settings.iter_mut().enumerate().skip(1) {
        if index < call.len() {
            let value = call.value(index)?;
            match number(call, &value, index) {
                Ok(number) => *setting = number,
                Err(error) => return Ok(error),
            }
        }
    }
    transform(call, &input, |value| {
        let mut numbers = settings.clone();
        numbers[0] = match number(call, value, 0) {
            Ok(number) => number,
            Err(error) => return error,
        };
        match operation(&numbers) {
            Ok(number) => finish(call, number),
            Err(kind) => call.fail(kind, "numeric_domain_or_overflow").into(),
        }
    })
}
