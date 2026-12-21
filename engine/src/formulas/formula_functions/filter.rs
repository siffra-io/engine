//! R136/R169: strict Boolean masks select an axis, preserving its values.

use super::array_data::{project, read};
use super::conditional::whole_result;
use crate::error::EngineError;
use crate::eval::Call;
use crate::kinds::ErrorKind;
use crate::ops;
use crate::value::{Literal, Value};

fn included(call: &Call<'_, '_>, value: &Value) -> Result<bool, Value> {
    match value {
        Value::Empty => Ok(false),
        Value::Literal(Literal::Boolean(b)) => Ok(*b),
        Value::Error(_) => Err(value.clone()),
        _ => Err(call
            .fail(ErrorKind::Value, "expected_boolean_mask")
            .argument(2)
            .received(value)
            .into()),
    }
}

fn selected(call: &Call<'_, '_>, mask: &Value) -> Result<Vec<usize>, Value> {
    let mut positions = Vec::new();
    let mut check = |index, value: &Value| -> Result<(), Value> {
        if included(call, value)? {
            positions.push(index);
        }
        Ok(())
    };
    match mask {
        Value::Array(array) => {
            for ((row, column), slot) in array.filled_cells() {
                check(row * array.columns() + column, slot.value().unwrap_or(&Value::Empty))?;
            }
        }
        Value::List(list) => {
            for (index, slot) in list.iter().enumerate() {
                check(index, slot.value().unwrap_or(&Value::Empty))?;
            }
        }
        _ => check(0, mask)?,
    }
    Ok(positions)
}

pub(crate) fn filter(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let data = match read(call)? {
        Ok(data) => data,
        Err(error) => return Ok(error),
    };
    let mask = call.value(1)?;
    if matches!(mask, Value::Error(_)) {
        return Ok(mask);
    }
    let (rows, columns) = ops::items(&data);
    let (mr, mc) = ops::items(&mask);
    let by_rows = mc == 1 && mr == rows;
    if !(by_rows || mr == 1 && mc == columns) {
        return Ok(call.fail(ErrorKind::Value, "mask_shape_mismatch").argument(2).into());
    }
    let keep = match selected(call, &mask) {
        Ok(keep) => keep,
        Err(error) => return Ok(error),
    };
    if keep.is_empty() {
        return if call.len() == 3 {
            whole_result(call.value(2)?)
        } else {
            Ok(call.fail(ErrorKind::Calc, "no_matching_positions").into())
        };
    }
    if by_rows {
        project(&data, &keep, &(0..columns).collect::<Vec<_>>())
    } else {
        project(&data, &(0..rows).collect::<Vec<_>>(), &keep)
    }
}
