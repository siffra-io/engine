//! R170/R172: shared argument checks; searching stays in the engine API.
use super::numeric::number;
use crate::error::EngineError;
use crate::eval::Call;
use crate::kinds::ErrorKind;
use crate::positions::Positional;
use crate::value::Value;
use crate::{Found, Matching, Order, Track};

pub(super) fn line(data: &Positional<'_>) -> Option<Track> {
    if data.columns() == 1 {
        Some(Track::Column(0))
    } else if data.rows() == 1 {
        Some(Track::Row(0))
    } else {
        None
    }
}

pub(super) fn fail(call: &Call<'_, '_>, argument: usize, code: &'static str) -> Value {
    call.fail(ErrorKind::Value, code).argument(argument as u32 + 1).into()
}

pub(super) fn setting(call: &mut Call<'_, '_>, index: usize, default: f64) -> Result<Result<f64, Value>, EngineError> {
    if index >= call.len() || call.is_omitted(index) {
        return Ok(Ok(default));
    }
    let value = call.value(index)?;
    Ok(number(call, &value, index))
}

pub(super) fn modes(call: &mut Call<'_, '_>, first: usize) -> Result<Result<(Matching, Order), Value>, EngineError> {
    let matching = match setting(call, first, 0.0)? {
        Ok(n) => match n.trunc() {
            0.0 => Matching::Exact,
            -1.0 => Matching::ExactOrSmaller,
            1.0 => Matching::ExactOrLarger,
            2.0 => Matching::Wildcard,
            _ => return Ok(Err(fail(call, first, "unknown_match_mode"))),
        },
        Err(error) => return Ok(Err(error)),
    };
    let order = match setting(call, first + 1, 1.0)? {
        Ok(n) => match n.trunc() {
            1.0 => Order::Forward,
            -1.0 => Order::Reverse,
            2.0 => Order::Ascending,
            -2.0 => Order::Descending,
            _ => return Ok(Err(fail(call, first + 1, "unknown_search_mode"))),
        },
        Err(error) => return Ok(Err(error)),
    };
    if matching == Matching::Wildcard && matches!(order, Order::Ascending | Order::Descending) {
        return Ok(Err(fail(call, first + 1, "wildcard_sorted")));
    }
    Ok(Ok((matching, order)))
}

pub(super) fn missing(call: &Call<'_, '_>, key: &Value) -> Value {
    call.fail(ErrorKind::NotAvailable, "not_found")
        .argument(1)
        .with(key.clone())
        .into()
}

pub(super) fn found(call: &Call<'_, '_>, key: &Value, found: Found) -> Result<usize, Value> {
    if matches!(key, Value::Error(_)) {
        return Err(key.clone());
    }
    match found {
        Found::At(at) => Ok(at),
        Found::Missing => Err(missing(call, key)),
        Found::Refused(code) => Err(fail(call, 0, code)),
    }
}
