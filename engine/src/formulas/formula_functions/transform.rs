//! FORMULAS.md F1/F2: one container level, preserving shape and item positions.

use crate::array::Array;
use crate::error::EngineError;
use crate::eval::Call;
use crate::kinds::ErrorKind;
use crate::list::List;
use crate::slot::Slot;
use crate::value::Value;

pub(super) fn transform(
    call: &Call<'_, '_>,
    value: &Value,
    scalar: impl Fn(&Value) -> Value,
) -> Result<Value, EngineError> {
    try_transform(call, value, |value| Ok(scalar(value)))
}

pub(super) fn try_transform(
    call: &Call<'_, '_>,
    value: &Value,
    scalar: impl Fn(&Value) -> Result<Value, EngineError>,
) -> Result<Value, EngineError> {
    try_transform_at(call, value, 0, scalar)
}

pub(super) fn transform_at(
    call: &Call<'_, '_>,
    value: &Value,
    argument: usize,
    scalar: impl Fn(&Value) -> Value,
) -> Result<Value, EngineError> {
    try_transform_at(call, value, argument, |value| Ok(scalar(value)))
}

fn try_transform_at(
    call: &Call<'_, '_>,
    value: &Value,
    argument: usize,
    scalar: impl Fn(&Value) -> Result<Value, EngineError>,
) -> Result<Value, EngineError> {
    let item = |value: &Value| match value {
        Value::Empty | Value::Literal(_) | Value::Error(_) => scalar(value),
        _ => Ok(call
            .fail(ErrorKind::Value, "unsupported_nested_value")
            .argument(argument as u32 + 1)
            .received(value)
            .into()),
    };
    Ok(match value {
        Value::Array(array) => {
            let mut result = Array::new(array.rows(), array.columns())?;
            for row in 0..array.rows() {
                for column in 0..array.columns() {
                    let value = array.get(row, column).and_then(Slot::value).unwrap_or(&Value::Empty);
                    result.set(row, column, Slot::new(item(value)?))?;
                }
            }
            result.into()
        }
        Value::List(list) => {
            let mut result = List::new();
            for slot in list.iter() {
                result.push(Slot::new(item(slot.value().unwrap_or(&Value::Empty))?))?;
            }
            result.into()
        }
        other => scalar(other)?,
    })
}
