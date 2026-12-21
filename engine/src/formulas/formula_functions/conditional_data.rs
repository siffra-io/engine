//! R168: bounded positional values; absent Array positions stay Empty.

use super::criteria::unsupported;
use crate::array::Array;
use crate::error::EngineError;
use crate::eval::Call;
use crate::lookup_index::Index;
use crate::positions::{Positional, Track};
use crate::slot::Slot;
use crate::value::Value;
use std::collections::BTreeSet;
use std::ops::ControlFlow;

pub(super) fn read(call: &mut Call<'_, '_>, index: usize) -> Result<Result<Value, Value>, EngineError> {
    let value = call.value(index)?;
    Ok(match value {
        Value::Object(_) | Value::Table(_) | Value::Grid(_) => {
            Err(unsupported(call, &value, index, "expected_iterable_or_scalar"))
        }
        _ => Ok(value),
    })
}

pub(super) fn shape(value: &Value) -> (usize, usize) {
    match value {
        Value::List(list) => (list.len(), 1),
        Value::Array(array) => (array.rows(), array.columns()),
        _ => (1, 1),
    }
}

pub(super) fn item(value: &Value, index: usize) -> Value {
    match value {
        Value::List(list) => list.get(index).and_then(Slot::value).cloned().unwrap_or_default(),
        Value::Array(array) => array
            .get(index / array.columns(), index % array.columns())
            .and_then(Slot::value)
            .cloned()
            .unwrap_or_default(),
        _ => value.clone(),
    }
}

pub(super) fn positions(value: &Value, positions: &mut BTreeSet<usize>) {
    match value {
        Value::List(list) => {
            for (index, slot) in list.iter().enumerate() {
                if slot.value().is_some_and(|v| !v.is_empty()) {
                    positions.insert(index);
                }
            }
        }
        Value::Array(array) => {
            for ((row, column), slot) in array.filled_cells() {
                if slot.value().is_some_and(|v| !v.is_empty()) {
                    positions.insert(row * array.columns() + column);
                }
            }
        }
        Value::Empty => {}
        _ => {
            positions.insert(0);
        }
    }
}

/// A range or criteria argument: stored slots read where they are, or the
/// value the argument evaluated to (an error, a List, an Array or one
/// value). Both read the same values at the same positions.
pub(super) enum Ranged<'a> {
    Place(Positional<'a>),
    Whole(Value),
}

/// The argument as `Ranged`: a reference read in place when it can be, else
/// its value as `read` gives it.
pub(super) fn open<'a>(call: &mut Call<'_, 'a>, index: usize) -> Result<Result<Ranged<'a>, Value>, EngineError> {
    if let Ok(positions) = call.positions(index)?
        && positions.in_place()
    {
        // Read as a value, a range too big for one Array can't be read.
        if !positions.is_list() && !Array::fits(positions.rows(), positions.columns()) {
            return Err(EngineError::OutOfRange);
        }
        return Ok(Ok(Ranged::Place(positions)));
    }
    Ok(read(call, index)?.map(Ranged::Whole))
}

impl Ranged<'_> {
    pub(super) fn shape(&self) -> (usize, usize) {
        match self {
            Ranged::Place(positions) => (positions.rows(), positions.columns()),
            Ranged::Whole(value) => shape(value),
        }
    }

    /// The run's index of every position of each value, for a single
    /// column read in place (R171); asks the run for one when it has none.
    pub(super) fn every(&self) -> Option<&Index> {
        match self {
            Ranged::Place(positions) if positions.columns() == 1 => positions.every(0),
            _ => None,
        }
    }

    /// The error the argument evaluated to, if it did.
    pub(super) fn error(&self) -> Option<&Value> {
        match self {
            Ranged::Whole(value @ Value::Error(_)) => Some(value),
            _ => None,
        }
    }

    /// Adds the positions that hold something, counted row by row.
    pub(super) fn filled(&self, filled: &mut Vec<usize>) -> Result<(), EngineError> {
        match self {
            Ranged::Place(positions) => {
                let columns = positions.columns();
                for column in 0..columns {
                    positions.scan(Track::Column(column), false, &mut |row, _| {
                        filled.push(row * columns + column);
                        ControlFlow::Continue(())
                    })?;
                }
            }
            Ranged::Whole(value) => {
                let mut set = BTreeSet::new();
                positions(value, &mut set);
                filled.extend(set);
            }
        }
        Ok(())
    }

    /// The value at a position counted row by row.
    pub(super) fn item(&self, index: usize) -> Result<Value, EngineError> {
        match self {
            Ranged::Place(positions) => {
                let columns = positions.columns().max(1);
                positions.get(index / columns, index % columns)
            }
            Ranged::Whole(value) => Ok(item(value, index)),
        }
    }
}
