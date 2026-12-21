//! Made-up lookup functions (R59), built only on the shared
//! groundwork: `Call::positions`, `Positional::search` and the reads of what
//! corresponds to a match. They show how XLOOKUP, XMATCH and VLOOKUP use it;
//! the real bodies are 's.
//!
//! - `TESTXMATCH(key, line, [match], [order])`: the position found, from 1.
//! - `TESTXLOOKUP(key, line, results, [match], [order])`: the result at the
//!   matching row or column; a row (or column) of results when there are
//!   several.
//! - `TESTVLOOKUP(key, data, column, [sorted])`: searches data's first
//!   column, answers the given column at the matching row.
//!
//! `match` is 0 exact, -1 exact or smaller, 1 exact or larger, 2 wildcard;
//! `order` is 1 forward, -1 reverse, 2 sorted ascending, -2 sorted
//! descending, as Excel numbers them.

use crate::functions::{Definition, Functions, Param, Takes};
use crate::*;

fn control(call: &mut Call<'_, '_>, index: usize) -> Result<Option<f64>, EngineError> {
    if index >= call.len() || call.is_omitted(index) {
        return Ok(None);
    }
    Ok(match call.value(index)? {
        Value::Literal(Literal::Number(n)) => Some(n),
        _ => Some(f64::NAN),
    })
}

/// The match and order controls from `first` on, or the error to give.
fn how(call: &mut Call<'_, '_>, first: usize) -> Result<Result<(Matching, Order), Value>, EngineError> {
    let how = match control(call, first)? {
        None => Some(Matching::Exact),
        Some(0.0) => Some(Matching::Exact),
        Some(-1.0) => Some(Matching::ExactOrSmaller),
        Some(1.0) => Some(Matching::ExactOrLarger),
        Some(2.0) => Some(Matching::Wildcard),
        Some(_) => None,
    };
    let order = match control(call, first + 1)? {
        None => Some(Order::Forward),
        Some(1.0) => Some(Order::Forward),
        Some(-1.0) => Some(Order::Reverse),
        Some(2.0) => Some(Order::Ascending),
        Some(-2.0) => Some(Order::Descending),
        Some(_) => None,
    };
    Ok(match (how, order) {
        (Some(how), Some(order)) => Ok((how, order)),
        _ => Err(call.fail(ErrorKind::Value, "unknown_mode").into()),
    })
}

/// The one line a lookup argument is: its column, or its row.
fn line_of(positions: &Positional<'_>) -> Option<Track> {
    if positions.columns() == 1 {
        Some(Track::Column(0))
    } else if positions.rows() == 1 {
        Some(Track::Row(0))
    } else {
        None
    }
}

fn not_found(call: &Call<'_, '_>, key: &Value) -> Value {
    call.fail(ErrorKind::NotAvailable, "not_found")
        .argument(1)
        .with(key.clone())
        .into()
}

/// The search both TESTXMATCH and TESTXLOOKUP make: the line and the
/// position found, or the value to give.
fn find(call: &mut Call<'_, '_>, controls: usize) -> Result<Result<(Track, usize), Value>, EngineError> {
    let key = call.value(0)?;
    if let Value::Error(_) = key {
        return Ok(Err(key));
    }
    let (how, order) = match how(call, controls)? {
        Ok(how) => how,
        Err(error) => return Ok(Err(error)),
    };
    let positions = match call.positions(1)? {
        Ok(positions) => positions,
        Err(error) => return Ok(Err(error)),
    };
    let Some(line) = line_of(&positions) else {
        return Ok(Err(call.fail(ErrorKind::Value, "expected_line").argument(2).into()));
    };
    Ok(match positions.search(line, &key, how, order)? {
        Found::At(at) => Ok((line, at)),
        Found::Missing => Err(not_found(call, &key)),
        Found::Refused(code) => Err(call.fail(ErrorKind::Value, code).into()),
    })
}

fn testxmatch(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    Ok(match find(call, 2)? {
        Ok((_, at)) => Value::number(at as f64 + 1.0),
        Err(value) => value,
    })
}

fn testxlookup(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let (line, at) = match find(call, 3)? {
        Ok(found) => found,
        Err(value) => return Ok(value),
    };
    let results = match call.positions(2)? {
        Ok(results) => results,
        Err(error) => return Ok(error),
    };
    let lookup = call.positions(1)?.map_err(|_| EngineError::OutOfRange)?;
    Ok(match line {
        Track::Column(_) if results.rows() == lookup.rows() => match results.columns() {
            1 => results.get(at, 0)?,
            _ => results.row(at)?,
        },
        Track::Row(_) if results.columns() == lookup.columns() => match results.rows() {
            1 => results.get(0, at)?,
            _ => results.column(at)?,
        },
        _ => call.fail(ErrorKind::Value, "mismatched_sizes").argument(3).into(),
    })
}

fn testvlookup(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let key = call.value(0)?;
    if let Value::Error(_) = key {
        return Ok(key);
    }
    let Some(column) = control(call, 2)?.filter(|n| *n >= 1.0) else {
        return Ok(call.fail(ErrorKind::Value, "bad_column").argument(3).into());
    };
    let (how, order) = match control(call, 3)? {
        Some(1.0) => (Matching::ExactOrSmaller, Order::Ascending),
        _ => (Matching::Exact, Order::Forward),
    };
    let data = match call.positions(1)? {
        Ok(data) => data,
        Err(error) => return Ok(error),
    };
    let column = column as usize - 1;
    if column >= data.columns() {
        return Ok(call.fail(ErrorKind::Ref, "column_outside").argument(3).into());
    }
    Ok(match data.search(Track::Column(0), &key, how, order)? {
        Found::At(row) => data.get(row, column)?,
        Found::Missing => not_found(call, &key),
        Found::Refused(code) => call.fail(ErrorKind::Value, code).into(),
    })
}

/// Adds the lookup functions to a test table.
pub(crate) fn define(functions: &mut Functions) {
    let reference = Param {
        takes: Takes::Reference,
        ..Param::default()
    };
    for (name, min, max, params, body) in [
        (
            "TESTXMATCH",
            2,
            4,
            vec![Param::default(), reference],
            testxmatch as crate::functions::Body,
        ),
        (
            "TESTXLOOKUP",
            3,
            5,
            vec![Param::default(), reference, reference],
            testxlookup,
        ),
        ("TESTVLOOKUP", 3, 4, vec![Param::default(), reference], testvlookup),
    ] {
        functions
            .define(
                name,
                Definition {
                    min,
                    max: Some(max),
                    params,
                    body: Some(body),
                    ..Definition::default()
                },
            )
            .unwrap();
    }
}
