//! Shared rules for choosing results in IF, IFS and SWITCH.

use super::alignment::{dimensions, item};
use crate::address::Address;
use crate::array::Array;
use crate::error::EngineError;
use crate::kinds::ErrorKind;
use crate::list::List;
use crate::ops;
use crate::slot::Slot;
use crate::value::Value;

pub(super) fn condition(value: &Value, at: &Address) -> Result<Result<bool, Value>, EngineError> {
    match value {
        Value::Empty | Value::Literal(_) | Value::Error(_) => ops::condition(value, at),
        _ => Ok(Err(Value::error_at(ErrorKind::Value, at))),
    }
}

pub(super) fn whole_result(value: Value) -> Result<Value, EngineError> {
    match value {
        Value::Grid(_) => Err(EngineError::GridNotAllowed),
        selected => Ok(selected),
    }
}

pub(super) fn result_item(value: Option<&Value>, at: &Address) -> Value {
    match value {
        Some(value @ (Value::Empty | Value::Literal(_) | Value::Error(_))) => value.clone(),
        Some(_) => Value::error_at(ErrorKind::Value, at),
        None => Value::error_at(ErrorKind::NotAvailable, at),
    }
}

#[derive(Clone)]
enum Choice {
    Pending,
    Selected(usize),
    Error(Value),
}

pub(super) struct Choices {
    rows: usize,
    columns: usize,
    is_array: bool,
    positions: Vec<Choice>,
    results: Vec<Value>,
}

impl Choices {
    pub(super) fn new(input: &Value) -> Result<Self, EngineError> {
        let (rows, columns) = dimensions(input).unwrap_or((1, 1));
        // List lengths are not subject to Array dimension limits.
        if matches!(input, Value::Array(_)) {
            Array::new(rows, columns)?;
        }
        Ok(Self {
            rows,
            columns,
            is_array: matches!(input, Value::Array(_)),
            positions: vec![Choice::Pending; rows * columns],
            results: Vec::new(),
        })
    }

    fn get(&self, row: usize, column: usize) -> &Choice {
        &self.positions[row * self.columns + column]
    }

    /// Mark errors from a SWITCH expression before any case is read.
    pub(super) fn check_input(
        &mut self,
        check: impl Fn(usize, usize) -> Result<(), Value>,
    ) -> Result<bool, EngineError> {
        let (_, pending) = self.test_positions(|row, column| Ok(check(row, column).map(|()| false)))?;
        Ok(pending)
    }

    /// Test unresolved positions and read the result once if any position matches.
    pub(super) fn select(
        &mut self,
        test: impl Fn(usize, usize) -> Result<Result<bool, Value>, EngineError>,
        result: impl FnOnce() -> Result<Value, EngineError>,
    ) -> Result<bool, EngineError> {
        let (matched, pending) = self.test_positions(test)?;
        if matched {
            self.results.push(result()?);
        }
        Ok(pending)
    }

    fn test_positions(
        &mut self,
        test: impl Fn(usize, usize) -> Result<Result<bool, Value>, EngineError>,
    ) -> Result<(bool, bool), EngineError> {
        let (mut matched, mut pending) = (false, false);
        for (offset, choice) in self.positions.iter_mut().enumerate() {
            if !matches!(choice, Choice::Pending) {
                continue;
            }
            match test(offset / self.columns, offset % self.columns)? {
                Ok(true) => {
                    *choice = Choice::Selected(self.results.len());
                    matched = true;
                }
                Ok(false) => pending = true,
                Err(error) => *choice = Choice::Error(error),
            }
        }
        Ok((matched, pending))
    }

    pub(super) fn finish(&self, default: Option<&Value>, at: &Address) -> Result<Value, EngineError> {
        let (rows, columns) = (self.rows, self.columns);
        let select = |row, column| {
            Slot::new(match self.get(row, column) {
                Choice::Selected(index) => result_item(item(&self.results[*index], row, column), at),
                Choice::Error(error) => error.clone(),
                Choice::Pending => result_item(default.and_then(|value| item(value, row, column)), at),
            })
        };
        if !self.is_array {
            return Ok(List::from_slots((0..rows).map(|row| select(row, 0)))?.into());
        }
        let mut result = Array::new(rows, columns)?;
        for row in 0..rows {
            for column in 0..columns {
                result.set(row, column, select(row, column))?;
            }
        }
        Ok(result.into())
    }
}
