//! R172: map keys without opening selected values; stack row/column answers.
use super::alignment::{dimensions, item};
use crate::array::Array;
use crate::list::List;
use crate::{EngineError, Slot, Value};

pub(super) fn map_keys(
    keys: &Value,
    answer: &mut impl FnMut(&Value) -> Result<Value, EngineError>,
) -> Result<Value, EngineError> {
    Ok(match keys {
        Value::List(list) => {
            let mut result = List::new();
            for slot in list.iter() {
                result.push(Slot::new(answer(slot.value().unwrap_or(&Value::Empty))?))?;
            }
            result.into()
        }
        Value::Array(array) => {
            let mut result = Array::new(array.rows(), array.columns())?;
            for row in 0..array.rows() {
                for column in 0..array.columns() {
                    let key = array.get(row, column).and_then(Slot::value).unwrap_or(&Value::Empty);
                    result.set(row, column, Slot::new(answer(key)?))?;
                }
            }
            result.into()
        }
        key => answer(key)?,
    })
}

/// Only Array keys stack: Lists keep each whole answer at its own item.
pub(super) fn stack(
    keys: &Array,
    width: usize,
    rows: bool,
    answer: &mut impl FnMut(&Value) -> Result<Value, EngineError>,
    invalid: &Value,
    padding: &Value,
) -> Result<Value, EngineError> {
    let count = if rows { keys.rows() } else { keys.columns() };
    let mut result = Array::new(if rows { count } else { width }, if rows { width } else { count })?;
    for at in 0..count {
        let key = keys
            .get(if rows { at } else { 0 }, if rows { 0 } else { at })
            .and_then(Slot::value)
            .unwrap_or(&Value::Empty);
        let selected = answer(key)?;
        let wrong = dimensions(&selected).is_some_and(|(r, c)| if rows { r != 1 } else { c != 1 });
        for across in 0..width {
            let (r, c) = if rows { (0, across) } else { (across, 0) };
            let value = if wrong {
                invalid.clone()
            } else {
                item(&selected, r, c).cloned().unwrap_or_else(|| padding.clone())
            };
            result.set(
                if rows { at } else { across },
                if rows { across } else { at },
                Slot::new(value),
            )?;
        }
    }
    Ok(result.into())
}
