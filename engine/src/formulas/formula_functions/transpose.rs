//! R169: exchange axes while preserving every selected value whole.

use super::array_data::read;
use crate::array::Array;
use crate::error::EngineError;
use crate::eval::Call;
use crate::ops;
use crate::slot::Slot;
use crate::value::Value;

pub(crate) fn transpose(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let data = match read(call)? {
        Ok(data) => data,
        Err(error) => return Ok(error),
    };
    let (rows, columns) = ops::items(&data);
    let mut result = Array::new(columns, rows)?;
    match data {
        Value::Array(array) => {
            for ((row, column), slot) in array.filled_cells() {
                result.set(column, row, Slot::new(slot.value().cloned().unwrap_or_default()))?;
            }
        }
        Value::List(list) => {
            for (row, slot) in list.iter().enumerate() {
                result.set(0, row, Slot::new(slot.value().cloned().unwrap_or_default()))?;
            }
        }
        _ => unreachable!("read normalizes scalar data"),
    }
    Ok(result.into())
}
