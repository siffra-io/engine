//! R173: IF/CHOOSE align only selected branches, using the arithmetic axes.
use super::alignment::{dimensions, item};
use super::conditional::result_item;
use crate::array::Array;
use crate::list::List;
use crate::{Call, EngineError, Slot, Value};

pub(super) fn assemble(
    call: &Call<'_, '_>,
    control: &Value,
    branches: &[Option<Value>],
    pick: impl Fn(&Value) -> Result<Result<usize, Value>, EngineError>,
) -> Result<Value, EngineError> {
    let (mut rows, mut columns) = dimensions(control).unwrap_or((1, 1));
    let mut array = matches!(control, Value::Array(_));
    let size = |a: usize, b: usize| {
        if a == 1 {
            b
        } else if b == 1 {
            a
        } else {
            a.max(b)
        }
    };
    for branch in branches.iter().flatten() {
        if let Some((r, c)) = dimensions(branch) {
            rows = size(rows, r);
            columns = size(columns, c);
        }
        array |= matches!(branch, Value::Array(_));
    }
    let select = |row, column| -> Result<Slot, EngineError> {
        let at = call.eval.ctx.at;
        let Some(value) = item(control, row, column) else {
            return Ok(Slot::new(Value::error_at(crate::ErrorKind::NotAvailable, at)));
        };
        let selected = match pick(value)? {
            Ok(index) => branches
                .get(index)
                .and_then(Option::as_ref)
                .and_then(|value| item(value, row, column)),
            Err(error) => return Ok(Slot::new(error)),
        };
        Ok(Slot::new(result_item(selected, at)))
    };
    if !array {
        let mut result = List::new();
        for row in 0..rows {
            result.push(select(row, 0)?)?;
        }
        return Ok(result.into());
    }
    let mut result = Array::new(rows, columns)?;
    for row in 0..rows {
        for column in 0..columns {
            result.set(row, column, select(row, column)?)?;
        }
    }
    Ok(result.into())
}
