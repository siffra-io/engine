//! XLOOKUP/XMATCH, on the engine-owned positional search.
use super::lookup::{fail, found, line, missing, modes};
use super::lookup_result::{map_keys, stack};
use crate::array::Array;
use crate::{Call, EngineError, Found, Track, Value};

pub(crate) fn xlookup(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let keys = call.value(0)?;
    if matches!(keys, Value::Error(_)) {
        return Ok(keys);
    }
    let data = match call.positions(1)? {
        Ok(data) => data,
        Err(error) => return Ok(error),
    };
    let Some(mut track) = line(&data) else {
        return Ok(fail(call, 1, "expected_line"));
    };
    let results = match call.positions(2)? {
        Ok(data) => data,
        Err(error) => return Ok(error),
    };
    // A single position is both a row and a column. Use the return range's
    // matching axis, so one key can select either a whole row or a column.
    if data.rows() == 1 && data.columns() == 1 && results.rows() != 1 && results.columns() == 1 {
        track = Track::Row(0);
    }
    let rows = matches!(track, Track::Column(_));
    if if rows {
        results.rows() != data.rows()
    } else {
        results.columns() != data.columns()
    } {
        return Ok(fail(call, 2, "mismatched_sizes"));
    }
    let (matching, order) = match modes(call, 4)? {
        Ok(modes) => modes,
        Err(error) => return Ok(error),
    };
    let width = if rows { results.columns() } else { results.rows() };
    if let Value::Array(array) = &keys {
        if array.rows() == 0 || array.columns() == 0 {
            return Ok(Array::new(array.rows(), array.columns())?.into());
        }
        if width > 1 && (if rows { array.columns() != 1 } else { array.rows() != 1 }) {
            return Ok(fail(call, 0, "unaligned_keys"));
        }
    }
    let mut fallback = None;
    let invalid = fail(call, 3, "expected_fallback_line");
    let padding = call
        .fail(crate::ErrorKind::NotAvailable, "missing_fallback_item")
        .argument(4)
        .into();
    let mut answer = |key: &Value| -> Result<Value, EngineError> {
        if matches!(key, Value::Error(_)) {
            return Ok(key.clone());
        }
        let position = data.search(track, key, matching, order)?;
        if position == Found::Missing {
            if call.len() > 3 && !call.is_omitted(3) {
                if fallback.is_none() {
                    fallback = Some(call.value(3)?);
                }
                return super::conditional::whole_result(fallback.as_ref().unwrap().clone());
            }
            return Ok(missing(call, key));
        }
        let at = match found(call, key, position) {
            Ok(at) => at,
            Err(error) => return Ok(error),
        };
        match (rows, width) {
            (true, 1) => results.get(at, 0),
            (false, 1) => results.get(0, at),
            (true, _) => results.row(at),
            (false, _) => results.column(at),
        }
    };
    if let Value::Array(array) = &keys
        && width > 1
    {
        return stack(array, width, rows, &mut answer, &invalid, &padding);
    }
    map_keys(&keys, &mut answer)
}

pub(crate) fn xmatch(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let keys = call.value(0)?;
    if matches!(keys, Value::Error(_)) {
        return Ok(keys);
    }
    let data = match call.positions(1)? {
        Ok(data) => data,
        Err(error) => return Ok(error),
    };
    let Some(track) = line(&data) else {
        return Ok(fail(call, 1, "expected_line"));
    };
    let (matching, order) = match modes(call, 2)? {
        Ok(modes) => modes,
        Err(error) => return Ok(error),
    };
    map_keys(&keys, &mut |key| {
        Ok(match found(call, key, data.search(track, key, matching, order)?) {
            Ok(at) => Value::number(at as f64 + 1.0),
            Err(error) => error,
        })
    })
}
