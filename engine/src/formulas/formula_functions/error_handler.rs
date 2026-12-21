//! Shared selection and shape rules for IFERROR and IFNA (FORMULAS.md).

use super::alignment::{dimensions, item};
use crate::array::Array;
use crate::error::EngineError;
use crate::eval::Call;
use crate::kinds::ErrorKind;
use crate::list::List;
use crate::slot::Slot;
use crate::value::Value;

pub(super) fn replace_error(
    call: &mut Call<'_, '_>,
    catches: impl Fn(ErrorKind) -> bool,
) -> Result<Value, EngineError> {
    let input = call.value(0)?;
    let Some((input_rows, input_columns)) = dimensions(&input) else {
        let selected = if input.error_kind().is_some_and(catches) {
            call.value(1)?
        } else {
            input
        };
        return match selected {
            Value::Grid(_) => Err(EngineError::GridNotAllowed),
            other => Ok(other),
        };
    };

    let (rows, columns) = (input_rows, input_columns);
    // Keep the input shape. A fallback is needed only for an immediate error
    // the function handles; it can never enlarge or promote the result.
    let needs_fallback = match &input {
        Value::List(list) => list
            .iter()
            .any(|slot| slot.value().and_then(Value::error_kind).is_some_and(&catches)),
        Value::Array(array) => array
            .filled_cells()
            .any(|(_, slot)| slot.value().and_then(Value::error_kind).is_some_and(&catches)),
        _ => false,
    };
    let fallback = needs_fallback.then(|| call.value(1)).transpose()?;
    let at = call.eval.ctx.at;
    let selected_slot = |row, column| {
        let selected = match item(&input, row, column) {
            Some(value) if !value.error_kind().is_some_and(&catches) => Some(value),
            _ => fallback.as_ref().and_then(|value| item(value, row, column)),
        };
        Slot::new(match selected {
            Some(value @ (Value::Empty | Value::Literal(_) | Value::Error(_))) => value.clone(),
            Some(_) => Value::error_at(ErrorKind::Value, at),
            None => Value::error_at(ErrorKind::NotAvailable, at),
        })
    };

    if matches!(input, Value::List(_)) {
        return Ok(List::from_slots((0..rows).map(|row| selected_slot(row, 0)))?.into());
    }
    let mut result = Array::new(rows, columns)?;
    for row in 0..rows {
        for column in 0..columns {
            result.set(row, column, selected_slot(row, column))?;
        }
    }
    Ok(result.into())
}
