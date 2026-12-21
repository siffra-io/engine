//! Stable R73 sorting; keys are evaluated before the infallible comparator.
use super::lookup::{fail, setting};
use super::reshape_data::{boolean, project, read};
use crate::sort::{SortKey, compare};
use crate::{Call, EngineError, Value};
use std::cmp::Ordering;

fn order(call: &mut Call<'_, '_>, index: usize) -> Result<Result<bool, Value>, EngineError> {
    Ok(match setting(call, index, 1.0)? {
        Ok(1.0) => Ok(false),
        Ok(-1.0) => Ok(true),
        Ok(_) => Err(fail(call, index, "invalid_sort_order")),
        Err(e) => Err(e),
    })
}

pub(crate) fn sort(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let data = match read(call, 0)? {
        Ok(d) => d,
        Err(e) => return Ok(e),
    };
    let index = match setting(call, 1, 1.0)? {
        Ok(n) => n.trunc(),
        Err(e) => return Ok(e),
    };
    let descending = match order(call, 2)? {
        Ok(b) => b,
        Err(e) => return Ok(e),
    };
    let by_column = match boolean(call, 3, false)? {
        Ok(b) => b,
        Err(e) => return Ok(e),
    };
    let (count, across) = if by_column {
        (data.columns(), data.rows())
    } else {
        (data.rows(), data.columns())
    };
    if index < 1.0 || index > across as f64 {
        return Ok(fail(call, 1, "invalid_sort_index"));
    }
    let key_at = index as usize - 1;
    let mut keys = Vec::with_capacity(count);
    for at in 0..count {
        let value = if by_column {
            data.get(key_at, at)?
        } else {
            data.get(at, key_at)?
        };
        keys.push(SortKey::of(&value));
    }
    let mut sorted: Vec<_> = (0..count).collect();
    sorted.sort_by(|&a, &b| compare(&keys[a], &keys[b], descending));
    if by_column {
        project(&data, &(0..data.rows()).collect::<Vec<_>>(), &sorted)
    } else {
        project(&data, &sorted, &(0..data.columns()).collect::<Vec<_>>())
    }
}

pub(crate) fn sort_by(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let data = match read(call, 0)? {
        Ok(d) => d,
        Err(e) => return Ok(e),
    };
    let mut keys = Vec::new();
    for index in (1..call.len()).step_by(2) {
        let by = match read(call, index)? {
            Ok(d) => d,
            Err(e) => return Ok(e),
        };
        if by.rows() != data.rows() || by.columns() != 1 {
            return Ok(fail(call, index, "sort_key_shape_mismatch"));
        }
        let descending = match order(call, index + 1)? {
            Ok(b) => b,
            Err(e) => return Ok(e),
        };
        let mut values = Vec::with_capacity(by.rows());
        for r in 0..by.rows() {
            values.push(SortKey::of(&by.get(r, 0)?));
        }
        keys.push((values, descending));
    }
    let mut sorted: Vec<_> = (0..data.rows()).collect();
    sorted.sort_by(|&a, &b| {
        for (key, descending) in &keys {
            let ordering = compare(&key[a], &key[b], *descending);
            if ordering != Ordering::Equal {
                return ordering;
            }
        }
        Ordering::Equal
    });
    project(&data, &sorted, &(0..data.columns()).collect::<Vec<_>>())
}
