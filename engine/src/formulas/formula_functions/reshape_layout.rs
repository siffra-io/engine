//! Flatten, wrap and expand positional data without converting values.
use super::lookup::{fail, setting};
use super::reshape_data::{boolean, build, padding, read};
use crate::array::Array;
use crate::list::List;
use crate::{Call, EngineError, ErrorKind, Slot, Value};

pub(crate) fn flatten_axis(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let data = match read(call, 0)? {
        Ok(d) => d,
        Err(e) => return Ok(e),
    };
    let ignore = match setting(call, 1, 0.0)? {
        Ok(n) if (0.0..=3.0).contains(&n.trunc()) => n.trunc() as u8,
        Ok(_) => return Ok(fail(call, 1, "invalid_ignore_mode")),
        Err(e) => return Ok(e),
    };
    let by_column = match boolean(call, 2, false)? {
        Ok(b) => b,
        Err(e) => return Ok(e),
    };
    let (outer, inner) = if by_column {
        (data.columns(), data.rows())
    } else {
        (data.rows(), data.columns())
    };
    let list = call.name() == "TOCOL";
    let mut items = List::new();
    let mut selected = Vec::new();
    for a in 0..outer {
        for b in 0..inner {
            let value = if by_column { data.get(b, a)? } else { data.get(a, b)? };
            if (ignore & 1 != 0 && value.is_empty()) || (ignore & 2 != 0 && matches!(value, Value::Error(_))) {
                continue;
            }
            if list {
                items.push(Slot::new(value))?;
            } else {
                if selected.len() == crate::limits::GRID_COLUMNS as usize {
                    return Err(EngineError::OutOfRange);
                }
                selected.push(Slot::new(value));
            }
        }
    }
    if items.is_empty() && selected.is_empty() {
        return Ok(call.fail(ErrorKind::Calc, "empty_array_result").into());
    }
    if list {
        Ok(items.into())
    } else {
        Ok(Array::from_rows(vec![selected])?.into())
    }
}

pub(crate) fn wrap_axis(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let data = match read(call, 0)? {
        Ok(d) => d,
        Err(e) => return Ok(e),
    };
    if data.rows() != 1 && data.columns() != 1 {
        return Ok(fail(call, 0, "expected_vector"));
    }
    let requested = match setting(call, 1, 0.0)? {
        Ok(n) if n >= 1.0 => n.trunc() as usize,
        Ok(_) => return Ok(call.fail(ErrorKind::Num, "invalid_wrap_count").argument(2).into()),
        Err(e) => return Ok(e),
    };
    let count = data.rows() * data.columns();
    if count == 0 {
        return Ok(call.fail(ErrorKind::Calc, "empty_array_result").into());
    }
    let width = requested.min(count);
    let lines = count.div_ceil(width);
    let columns_first = call.name() == "WRAPCOLS";
    let (rows, columns) = if columns_first { (width, lines) } else { (lines, width) };
    Array::new(rows, columns)?;
    let pad = match padding(call, 2, !count.is_multiple_of(width))? {
        Ok(v) => v,
        Err(e) => return Ok(e),
    };
    build(rows, columns, false, |r, c| {
        let at = if columns_first { c * width + r } else { r * width + c };
        if at >= count {
            Ok(pad.clone())
        } else if data.columns() == 1 {
            data.get(at, 0)
        } else {
            data.get(0, at)
        }
    })
}

pub(crate) fn expand(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let data = match read(call, 0)? {
        Ok(d) => d,
        Err(e) => return Ok(e),
    };
    let mut dimensions = [data.rows(), data.columns()];
    for (axis, original) in dimensions.iter_mut().enumerate() {
        let index = axis + 1;
        *original = match setting(call, index, *original as f64)? {
            Ok(n) if n.trunc() >= *original as f64 => n.trunc() as usize,
            Ok(_) => return Ok(fail(call, index, "expand_cannot_shrink")),
            Err(e) => return Ok(e),
        };
    }
    let [rows, columns] = dimensions;
    Array::new(rows, columns)?;
    let pad = match padding(call, 3, rows > data.rows() || columns > data.columns())? {
        Ok(v) => v,
        Err(e) => return Ok(e),
    };
    build(rows, columns, false, |r, c| {
        if r < data.rows() && c < data.columns() {
            data.get(r, c)
        } else {
            Ok(pad.clone())
        }
    })
}
