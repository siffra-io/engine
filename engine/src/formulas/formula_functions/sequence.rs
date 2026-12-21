//! R84/R90: a bounded numeric Array, never implicit placement.

use super::numeric::{finish, number};
use crate::array::Array;
use crate::error::EngineError;
use crate::eval::Call;
use crate::kinds::ErrorKind;
use crate::slot::Slot;
use crate::value::Value;

pub(crate) fn sequence(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let mut inputs = [1.0; 4];
    for (index, input) in inputs.iter_mut().enumerate().take(call.len()) {
        if call.is_omitted(index) {
            continue;
        }
        let value = call.value(index)?;
        *input = match number(call, &value, index) {
            Ok(number) => number,
            Err(error) => return Ok(error),
        };
    }
    let [rows, columns, start, step] = inputs;
    if rows < 0.0 || columns < 0.0 {
        return Ok(call.fail(ErrorKind::Value, "negative_dimensions").into());
    }
    let (rows, columns) = (rows.trunc(), columns.trunc());
    if rows == 0.0 || columns == 0.0 {
        return Ok(call.fail(ErrorKind::Calc, "empty_array_result").into());
    }
    let mut result = Array::new(rows as usize, columns as usize)?;
    let mut next = start;
    for row in 0..result.rows() {
        for column in 0..result.columns() {
            let value = finish(call, next);
            result.set(row, column, Slot::new(value))?;
            next += step;
        }
    }
    Ok(result.into())
}
