//! R169: positional data, with scalar inputs represented as 1-by-1 Arrays.

use crate::array::Array;
use crate::error::EngineError;
use crate::eval::Call;
use crate::kinds::ErrorKind;
use crate::list::List;
use crate::ops;
use crate::slot::Slot;
use crate::value::Value;

pub(super) fn read(call: &mut Call<'_, '_>) -> Result<Result<Value, Value>, EngineError> {
    let value = call.value(0)?;
    Ok(match value {
        Value::List(_) | Value::Array(_) => Ok(value),
        Value::Error(_) => Err(value),
        Value::Empty | Value::Literal(_) => {
            let mut array = Array::new(1, 1)?;
            array.set(0, 0, Slot::new(value))?;
            Ok(array.into())
        }
        _ => Err(call
            .fail(ErrorKind::Value, "expected_iterable_or_scalar")
            .argument(1)
            .received(&value)
            .into()),
    })
}

/// Selects immediate positions, without reading inside the selected values.
pub(super) fn project(value: &Value, rows: &[usize], columns: &[usize]) -> Result<Value, EngineError> {
    if matches!(value, Value::List(_)) {
        return Ok(List::from_slots(rows.iter().map(|&row| Slot::new(ops::item(value, row, 0))))?.into());
    }
    let mut result = Array::new(rows.len(), columns.len())?;
    for (r, &row) in rows.iter().enumerate() {
        for (c, &column) in columns.iter().enumerate() {
            result.set(r, c, Slot::new(ops::item(value, row, column)))?;
        }
    }
    Ok(result.into())
}
