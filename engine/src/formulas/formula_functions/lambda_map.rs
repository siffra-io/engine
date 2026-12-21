//! R183: MAP, BYROW, BYCOL and MAKEARRAY call a function value once
//! per position, row, column or element, and keep one value from each call.

use super::lambda_common::{Walked, each, function, list_of, wrong_count};
use super::numeric::number;
use crate::array::Array;
use crate::error::EngineError;
use crate::eval::Call;
use crate::eval_local::Given;
use crate::kinds::ErrorKind;
use crate::limits::ARRAY_ELEMENTS;
use crate::slot::Slot;
use crate::value::Value;

/// MAP(data1, [data2…], function): the function is called with the values
/// at each position of every input, and the answers keep the first input's
/// kind and size. Every input has the same rows and columns.
pub(crate) fn map(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let last = call.len() - 1;
    let mut inputs: Vec<Result<Walked, Value>> = Vec::with_capacity(last);
    for index in 0..last {
        if call.is_omitted(index) {
            return Ok(call
                .fail(ErrorKind::Value, "missing_input")
                .argument(index as u32 + 1)
                .into());
        }
        let value = call.value(index)?;
        if let Value::Error(_) = value {
            inputs.push(Err(value));
            continue;
        }
        // A whole Object, Table or Grid can't be gone through (F3).
        match Walked::of(call, value, index) {
            Ok(positions) => inputs.push(Ok(positions)),
            Err(refused) => return Ok(refused),
        }
    }
    let size = |input: &Result<Walked, Value>| match input {
        Ok(positions) => (positions.rows(), positions.columns()),
        Err(_) => (1, 1),
    };
    let (rows, columns) = size(&inputs[0]);
    if let Some(index) = inputs.iter().position(|input| size(input) != (rows, columns)) {
        return Ok(call
            .fail(ErrorKind::Value, "sizes_differ")
            .argument(index as u32 + 1)
            .with(Value::number(rows as f64))
            .with(Value::number(columns as f64))
            .into());
    }
    // An input that is an error passes through (R89).
    if let Some(Err(error)) = inputs.iter().find(|input| input.is_err()) {
        return Ok(error.clone());
    }
    let inputs: Vec<Walked> = inputs.into_iter().filter_map(Result::ok).collect();
    let function = match function(call, last)? {
        Ok(function) => function,
        Err(error) => return Ok(error),
    };
    if !call.accepts(&function, inputs.len()) {
        return Ok(wrong_count(call, last, inputs.len()));
    }
    let first = inputs[0].clone();
    let make = move |at: usize| {
        Ok(inputs
            .iter()
            .map(|input| (input.get(at / columns, at % columns), false))
            .collect())
    };
    each(call, function, rows * columns, make, move |answers| {
        first.shaped(answers)
    })
}

/// BYROW(data, function) and BYCOL(data, function): one call per row or
/// column, given it as a one-row or one-column Array, and a List of the
/// answers (R183). A List is one column: BYROW gives each item on its own,
/// BYCOL the whole List once.
pub(crate) fn by_line(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let by_row = call.name().eq_ignore_ascii_case("BYROW");
    let value = call.value(0)?;
    let data = match Walked::of(call, value, 0) {
        Ok(data) => data,
        Err(error) => return Ok(error),
    };
    let function = match function(call, 1)? {
        Ok(function) => function,
        Err(error) => return Ok(error),
    };
    if !call.accepts(&function, 1) {
        return Ok(wrong_count(call, 1, 1));
    }
    let count = match &data {
        Walked::One(_) => 1,
        Walked::List(list) if by_row => list.len(),
        Walked::List(_) => 1,
        Walked::Array(array) if by_row => array.rows(),
        Walked::Array(array) => array.columns(),
    };
    let make = move |line: usize| -> Result<Given, EngineError> {
        let value = match &data {
            Walked::One(value) => value.clone(),
            Walked::List(_) if by_row => data.get(line, 0),
            Walked::List(list) => Value::List(list.clone()),
            Walked::Array(array) => {
                let across = if by_row { array.columns() } else { array.rows() };
                let mut part = if by_row {
                    Array::new(1, across)?
                } else {
                    Array::new(across, 1)?
                };
                for step in 0..across {
                    let (row, column) = if by_row { (line, step) } else { (step, line) };
                    let value = data.get(row, column);
                    if !value.is_empty() {
                        let (r, c) = if by_row { (0, step) } else { (step, 0) };
                        part.set(r, c, Slot::new(value))?;
                    }
                }
                Value::from(part)
            }
        };
        Ok(vec![(value, false)])
    };
    each(call, function, count, make, list_of)
}

/// MAKEARRAY(rows, columns, function): an Array whose element at each row
/// and column, counted from 1, is the function's answer for them (R183).
/// The counts are scalar Numbers (S2), truncated, at least 1.
pub(crate) fn makearray(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let mut counts = [0usize; 2];
    for (index, count) in counts.iter_mut().enumerate() {
        let value = call.value(index)?;
        let n = match value {
            Value::Literal(crate::value::Literal::Number(_)) | Value::Error(_) => match number(call, &value, index) {
                Ok(n) => n.trunc(),
                Err(error) => return Ok(error),
            },
            other => {
                return Ok(call
                    .fail(ErrorKind::Value, "expected_number")
                    .argument(index as u32 + 1)
                    .received(&other)
                    .with(other.clone())
                    .into());
            }
        };
        if n < 1.0 {
            return Ok(call
                .fail(ErrorKind::Value, "count_below_one")
                .argument(index as u32 + 1)
                .with(Value::number(n))
                .into());
        }
        if n > ARRAY_ELEMENTS as f64 {
            return Ok(too_many(call));
        }
        *count = n as usize;
    }
    let [rows, columns] = counts;
    if rows.saturating_mul(columns) > ARRAY_ELEMENTS {
        return Ok(too_many(call));
    }
    let function = match function(call, 2)? {
        Ok(function) => function,
        Err(error) => return Ok(error),
    };
    if !call.accepts(&function, 2) {
        return Ok(wrong_count(call, 2, 2));
    }
    let make = move |at: usize| {
        Ok(vec![
            (Value::number((at / columns + 1) as f64), false),
            (Value::number((at % columns + 1) as f64), false),
        ])
    };
    let finish = move |answers: Vec<Value>| {
        let mut out = Array::new(rows, columns)?;
        for (at, answer) in answers.into_iter().enumerate() {
            if !answer.is_empty() {
                out.set(at / columns, at % columns, Slot::new(answer))?;
            }
        }
        Ok(Value::from(out))
    };
    each(call, function, rows * columns, make, finish)
}

fn too_many(call: &Call<'_, '_>) -> Value {
    call.fail(ErrorKind::Num, "too_many_elements")
        .with(Value::number(ARRAY_ELEMENTS as f64))
        .into()
}
