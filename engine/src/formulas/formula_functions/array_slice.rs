//! R169: signed axis counts select positions and preserve List/Array kind.

use super::array_data::{project, read};
use super::numeric::number;
use crate::error::EngineError;
use crate::eval::Call;
use crate::kinds::ErrorKind;
use crate::ops;
use crate::value::Value;
use std::ops::Range;

fn axis(length: usize, count: Option<f64>, dropping: bool) -> Range<usize> {
    let Some(count) = count else { return 0..length };
    let n = count.abs().min(length as f64) as usize;
    match (dropping, count >= 0.0) {
        (false, true) => 0..n,
        (false, false) => length - n..length,
        (true, true) => n..length,
        (true, false) => 0..length - n,
    }
}

pub(crate) fn array_slice(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let data = match read(call)? {
        Ok(data) => data,
        Err(error) => return Ok(error),
    };
    let mut counts = [None, None];
    for (offset, count) in counts.iter_mut().enumerate() {
        let index = offset + 1;
        if index >= call.len() || call.is_omitted(index) {
            continue;
        }
        let value = call.value(index)?;
        *count = Some(match number(call, &value, index) {
            Ok(n) => n.trunc(),
            Err(error) => return Ok(error),
        });
    }
    let (rows, columns) = ops::items(&data);
    let dropping = call.name() == "DROP";
    let rows = axis(rows, counts[0], dropping);
    let columns = axis(columns, counts[1], dropping);
    if rows.is_empty() || columns.is_empty() {
        return Ok(call.fail(ErrorKind::Calc, "empty_array_result").into());
    }
    project(&data, &rows.collect::<Vec<_>>(), &columns.collect::<Vec<_>>())
}
