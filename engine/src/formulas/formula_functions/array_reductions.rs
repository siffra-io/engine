//! Strict, position-aware array reductions.
use super::aggregate::{add_argument, sum};
use super::numeric::{finish, number};
use super::paired_statistics::numeric;
use super::reshape_data::read;
use crate::{Call, EngineError, ErrorKind, Value};

pub(crate) fn sumproduct(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    if call.len() == 1 {
        return sum(call);
    }
    let mut arrays = Vec::with_capacity(call.len());
    let mut dimensions = None;
    for index in 0..call.len() {
        let data = match read(call, index)? {
            Ok(data) => data,
            Err(error) => return Ok(error),
        };
        let shape = (data.rows(), data.columns());
        if *dimensions.get_or_insert(shape) != shape {
            return Ok(call
                .fail(ErrorKind::Value, "sumproduct_shape_mismatch")
                .argument(index as u32 + 1)
                .into());
        }
        arrays.push(data);
    }
    let (rows, columns) = dimensions.unwrap_or_default();
    let mut total = 0.0;
    for row in 0..rows {
        for column in 0..columns {
            let mut product = 1.0;
            let mut zero = false;
            for (index, data) in arrays.iter().enumerate() {
                match number(call, &data.get(row, column)?, index) {
                    Ok(0.0) => zero = true,
                    Ok(n) => product *= n,
                    Err(error) => return Ok(error),
                }
            }
            if !zero {
                total += product;
            }
        }
    }
    Ok(finish(call, total))
}

pub(crate) fn paired_squares(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let a = match read(call, 0)? {
        Ok(data) => data,
        Err(error) => return Ok(error),
    };
    let b = match read(call, 1)? {
        Ok(data) => data,
        Err(error) => return Ok(error),
    };
    let count = a.rows() * a.columns();
    if count != b.rows() * b.columns() {
        return Ok(call
            .fail(ErrorKind::NotAvailable, "paired_position_count_mismatch")
            .into());
    }
    let term: fn(f64, f64) -> f64 = match call.name() {
        "SUMX2MY2" => |a, b| {
            if a.abs() == b.abs() { 0.0 } else { (a - b) * (a + b) }
        },
        "SUMX2PY2" => |a, b| a * a + b * b,
        "SUMXMY2" => |a, b| (a - b).powi(2),
        _ => unreachable!(),
    };
    let mut total = 0.0;
    let mut seen = false;
    for i in 0..count {
        let x = match numeric(call, a.get(i / a.columns(), i % a.columns())?, 0) {
            Ok(x) => x,
            Err(error) => return Ok(error),
        };
        let y = match numeric(call, b.get(i / b.columns(), i % b.columns())?, 1) {
            Ok(y) => y,
            Err(error) => return Ok(error),
        };
        if let (Some(x), Some(y)) = (x, y) {
            total += term(x, y);
            seen = true;
        }
    }
    Ok(if seen {
        finish(call, total)
    } else {
        call.fail(ErrorKind::Div0, "no_numeric_pairs").into()
    })
}

pub(crate) fn percentof(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let mut totals = [0.0; 2];
    for (index, total) in totals.iter_mut().enumerate() {
        if let Some(error) = add_argument(call, index, total)? {
            return Ok(error);
        }
    }
    let [subset, all] = totals;
    if !subset.is_finite() || !all.is_finite() {
        return Ok(finish(call, f64::NAN));
    }
    if all == 0.0 {
        return Ok(call.fail(ErrorKind::Div0, "zero_total").argument(2).into());
    }
    Ok(finish(call, subset / all))
}
