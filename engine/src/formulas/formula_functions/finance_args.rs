//! Typed controls shared by the financial functions.
use super::numeric::{finish, number};
use super::transform::transform;
use crate::{Call, EngineError, ErrorKind, Value};

pub(super) fn settings(
    call: &mut Call<'_, '_>,
    start: usize,
    values: &mut [f64],
) -> Result<Option<Value>, EngineError> {
    for (offset, output) in values.iter_mut().enumerate() {
        let index = start + offset;
        if index < call.len() && !call.is_omitted(index) {
            let value = call.value(index)?;
            *output = match number(call, &value, index) {
                Ok(number) => number,
                Err(error) => return Ok(Some(error)),
            };
        }
    }
    Ok(None)
}

pub(super) fn map<const N: usize>(
    call: &mut Call<'_, '_>,
    mut args: [f64; N],
    calculate: impl Fn([f64; N]) -> Result<f64, ErrorKind>,
) -> Result<Value, EngineError> {
    let input = match first(call)? {
        Ok(input) => input,
        Err(error) => return Ok(error),
    };
    if let Some(error) = settings(call, 1, &mut args[1..])? {
        return Ok(error);
    }
    map_first(call, &input, |value| {
        let mut args = args;
        args[0] = value;
        calculate(args)
    })
}

pub(super) fn first(call: &mut Call<'_, '_>) -> Result<Result<Value, Value>, EngineError> {
    let input = call.value(0)?;
    if !matches!(input, Value::List(_) | Value::Array(_))
        && let Err(error) = number(call, &input, 0)
    {
        return Ok(Err(error));
    }
    Ok(Ok(input))
}

pub(super) fn map_first(
    call: &Call<'_, '_>,
    input: &Value,
    calculate: impl Fn(f64) -> Result<f64, ErrorKind>,
) -> Result<Value, EngineError> {
    transform(call, input, |value| {
        let n = match number(call, value, 0) {
            Ok(n) => n,
            Err(error) => return error,
        };
        match calculate(n) {
            Ok(n) => finish(call, n),
            Err(kind) => call.fail(kind, "invalid_financial_arguments").into(),
        }
    })
}

pub(super) fn due(number: f64) -> Result<bool, ErrorKind> {
    match number {
        0.0 => Ok(false),
        1.0 => Ok(true),
        _ => Err(ErrorKind::Value),
    }
}
