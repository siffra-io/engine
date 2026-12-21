//! Positional reads and whole-value assembly, without changing engine APIs.
use super::lookup::fail;
use crate::array::Array;
use crate::list::List;
use crate::positions::Positional;
use crate::{Call, EngineError, Literal, Slot, Value};

pub(super) fn read<'a>(call: &mut Call<'_, 'a>, index: usize) -> Result<Result<Positional<'a>, Value>, EngineError> {
    let data = call.positions(index)?;
    if let Ok(data) = &data
        && !data.is_list()
    {
        // Match the Array limits of a value read, without copying the range.
        Array::new(data.rows(), data.columns())?;
    }
    Ok(data)
}

pub(super) fn boolean(
    call: &mut Call<'_, '_>,
    index: usize,
    default: bool,
) -> Result<Result<bool, Value>, EngineError> {
    if index >= call.len() || call.is_omitted(index) {
        return Ok(Ok(default));
    }
    Ok(match call.value(index)? {
        Value::Empty => Ok(false),
        Value::Literal(Literal::Boolean(b)) => Ok(b),
        value @ Value::Error(_) => Err(value),
        _ => Err(fail(call, index, "expected_boolean")),
    })
}

pub(super) fn build(
    rows: usize,
    columns: usize,
    list: bool,
    mut item: impl FnMut(usize, usize) -> Result<Value, EngineError>,
) -> Result<Value, EngineError> {
    if list {
        let mut result = List::new();
        for r in 0..rows {
            result.push(Slot::new(item(r, 0)?))?;
        }
        return Ok(result.into());
    }
    let mut result = Array::new(rows, columns)?;
    for r in 0..rows {
        for c in 0..columns {
            result.set(r, c, Slot::new(item(r, c)?))?;
        }
    }
    Ok(result.into())
}

pub(super) fn project(data: &Positional<'_>, rows: &[usize], columns: &[usize]) -> Result<Value, EngineError> {
    build(rows.len(), columns.len(), data.is_list(), |r, c| {
        data.get(rows[r], columns[c])
    })
}

pub(super) fn padding(
    call: &mut Call<'_, '_>,
    index: usize,
    needed: bool,
) -> Result<Result<Value, Value>, EngineError> {
    if !needed || index >= call.len() || call.is_omitted(index) {
        return Ok(Ok(Value::Empty));
    }
    Ok(match call.value(index)? {
        value @ (Value::Empty | Value::Literal(_) | Value::Error(_)) => Ok(value),
        _ => Err(fail(call, index, "expected_scalar_padding")),
    })
}
