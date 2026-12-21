//! R206: typed Date/Time reads and one-level transforms.
use super::transform::transform;
use crate::calendar::{DAY_MS, MAX_DAY, MIN_DAY};
use crate::{Call, EngineError, ErrorKind, Literal, Value};

pub(super) fn fail(call: &Call<'_, '_>, index: usize, kind: ErrorKind, code: &str) -> Value {
    call.fail(kind, code).argument(index as u32 + 1).into()
}

pub(super) fn date(call: &Call<'_, '_>, value: &Value, index: usize) -> Result<i64, Value> {
    let number = match value {
        Value::Literal(Literal::Date(day)) if day.fract() == 0.0 => *day,
        Value::Literal(Literal::DateTime(ms)) => (*ms / DAY_MS).floor(),
        Value::Literal(Literal::Date(_)) => f64::NAN,
        Value::Error(_) => return Err(value.clone()),
        _ => return Err(fail(call, index, ErrorKind::Value, "expected_date")),
    };
    if number.is_finite() && (MIN_DAY as f64..=MAX_DAY as f64).contains(&number) {
        Ok(number as i64)
    } else {
        Err(fail(call, index, ErrorKind::Num, "invalid_calendar_date"))
    }
}

pub(super) fn time(call: &Call<'_, '_>, value: &Value) -> Result<f64, Value> {
    match value {
        Value::Literal(Literal::Date(_)) => date(call, value, 0).map(|_| 0.0),
        Value::Literal(Literal::DateTime(ms)) => date(call, value, 0).map(|_| ms.rem_euclid(DAY_MS)),
        Value::Literal(Literal::Time(ms)) if ms.is_finite() && (0.0..DAY_MS).contains(ms) => Ok(*ms),
        Value::Literal(Literal::Time(_)) => Err(fail(call, 0, ErrorKind::Num, "invalid_time")),
        Value::Error(_) => Err(value.clone()),
        _ => Err(fail(call, 0, ErrorKind::Value, "expected_time")),
    }
}

pub(super) fn first(call: &mut Call<'_, '_>) -> Result<Result<Value, Value>, EngineError> {
    let input = call.value(0)?;
    if !matches!(input, Value::List(_) | Value::Array(_))
        && let Err(error) = date(call, &input, 0)
    {
        return Ok(Err(error));
    }
    Ok(Ok(input))
}

pub(super) fn date_arg(call: &mut Call<'_, '_>, index: usize) -> Result<Result<i64, Value>, EngineError> {
    let value = call.value(index)?;
    Ok(date(call, &value, index))
}

pub(super) fn map(call: &Call<'_, '_>, input: &Value, operation: impl Fn(i64) -> Value) -> Result<Value, EngineError> {
    transform(call, input, |value| match date(call, value, 0) {
        Ok(day) => operation(day),
        Err(error) => error,
    })
}

/// A computed Date, or #NUM! invalid_calendar_date naming the argument
/// (counted from 0) that moved it off the calendar.
pub(super) fn result(call: &Call<'_, '_>, day: Option<i64>, index: usize) -> Value {
    match day.filter(|day| (MIN_DAY..=MAX_DAY).contains(day)) {
        Some(day) => Value::Literal(Literal::Date(day as f64)),
        None => fail(call, index, ErrorKind::Num, "invalid_calendar_date"),
    }
}
