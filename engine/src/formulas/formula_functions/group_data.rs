//! R205: owned rectangular inputs and typed group keys.
use super::lambda_common::Walked;
use super::lookup::{fail, setting};
use crate::eval::Call;
use crate::lookup_index::Hashed;
use crate::{EngineError, Literal, Value};

#[derive(Clone)]
pub(super) struct GroupData {
    pub(super) rows: usize,
    pub(super) columns: usize,
    pub(super) values: Vec<Value>,
}

impl GroupData {
    pub(super) fn read(call: &mut Call<'_, '_>, index: usize) -> Result<Result<Self, Value>, EngineError> {
        let value = call.value(index)?;
        let data = match Walked::of(call, value, index) {
            Ok(data) => data,
            Err(error) => return Ok(Err(error)),
        };
        let (rows, columns) = (data.rows(), data.columns());
        crate::array::Array::new(rows, columns)?;
        let values = (0..rows)
            .flat_map(|r| (0..columns).map(move |c| (r, c)))
            .map(|(r, c)| data.get(r, c))
            .collect();
        Ok(Ok(GroupData { rows, columns, values }))
    }

    pub(super) fn get(&self, row: usize, column: usize) -> &Value {
        &self.values[row * self.columns + column]
    }
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub(super) enum GroupKey {
    Empty,
    Literal(Hashed),
}

pub(super) fn key(call: &Call<'_, '_>, value: &Value, index: usize) -> Result<GroupKey, Value> {
    match value {
        Value::Empty => Ok(GroupKey::Empty),
        Value::Literal(literal) => Ok(GroupKey::Literal(Hashed::of(literal))),
        Value::Error(_) => Err(value.clone()),
        _ => Err(fail(call, index, "expected_scalar_key")),
    }
}

/// A setting is a scalar Number (S2/S5); Empty keeps the shared zero rule.
pub(super) fn mode(
    call: &mut Call<'_, '_>,
    index: usize,
    default: i32,
    min: i32,
    max: i32,
) -> Result<Result<i32, Value>, EngineError> {
    Ok(match setting(call, index, default as f64)? {
        Ok(number) if number == number.trunc() && number >= min as f64 && number <= max as f64 => Ok(number as i32),
        Ok(_) => Err(fail(call, index, "invalid_grouping_mode")),
        Err(error) => Err(error),
    })
}

pub(super) fn filtered(
    call: &mut Call<'_, '_>,
    index: usize,
    rows: usize,
) -> Result<Result<Vec<usize>, Value>, EngineError> {
    if index >= call.len() || call.is_omitted(index) {
        return Ok(Ok((0..rows).collect()));
    }
    let value = call.value(index)?;
    if !matches!(value, Value::List(_) | Value::Array(_)) {
        return Ok(Err(if matches!(value, Value::Error(_)) {
            value
        } else {
            fail(call, index, "expected_boolean_filter")
        }));
    }
    let data = match Walked::of(call, value, index) {
        Ok(data) => data,
        Err(error) => return Ok(Err(error)),
    };
    if data.rows() != rows || data.columns() != 1 {
        return Ok(Err(fail(call, index, "sizes_differ")));
    }
    let mut keep = Vec::new();
    for r in 0..rows {
        match data.get(r, 0) {
            Value::Literal(Literal::Boolean(true)) => keep.push(r),
            Value::Literal(Literal::Boolean(false)) => {}
            error @ Value::Error(_) => return Ok(Err(error)),
            _ => return Ok(Err(fail(call, index, "expected_boolean_filter"))),
        }
    }
    Ok(Ok(keep))
}
