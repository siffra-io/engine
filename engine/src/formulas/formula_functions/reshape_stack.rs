//! Stack complete rectangles; uncovered positions remain sparse Empty.
use super::lookup::fail;
use super::reshape_data::read;
use crate::array::Array;
use crate::list::List;
use crate::{Call, EngineError, Slot, Value};

pub(crate) fn stack_axes(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let vertical = call.name() == "VSTACK";
    let mut inputs = Vec::with_capacity(call.len());
    let (mut rows, mut columns) = (0usize, 0usize);
    let mut lists = vertical;
    for index in 0..call.len() {
        if call.is_omitted(index) {
            return Ok(fail(call, index, "missing_stack_input"));
        }
        let data = match read(call, index)? {
            Ok(d) => d,
            Err(e) => return Ok(e),
        };
        lists &= data.is_list();
        if vertical {
            rows = rows.checked_add(data.rows()).ok_or(EngineError::OutOfRange)?;
            columns = columns.max(data.columns());
        } else {
            rows = rows.max(data.rows());
            columns = columns.checked_add(data.columns()).ok_or(EngineError::OutOfRange)?;
        }
        inputs.push(data);
    }
    if lists {
        let mut result = List::new();
        for data in inputs {
            for r in 0..data.rows() {
                result.push(Slot::new(data.get(r, 0)?))?;
            }
        }
        return Ok(result.into());
    }
    let mut result = Array::new(rows, columns)?;
    let (mut top, mut left) = (0, 0);
    for data in inputs {
        for r in 0..data.rows() {
            for c in 0..data.columns() {
                result.set(top + r, left + c, Slot::new(data.get(r, c)?))?;
            }
        }
        if vertical {
            top += data.rows();
        } else {
            left += data.columns();
        }
    }
    Ok(result.into())
}
