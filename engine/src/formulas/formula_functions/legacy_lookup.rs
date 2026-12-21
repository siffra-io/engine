//! Legacy names keep their signatures and defaults, with R170 search.
use super::lookup::{fail, found, line, setting};
use super::lookup_result::map_keys;
use super::numeric::number;
use crate::{Call, EngineError, ErrorKind, Literal, Matching, Order, Track, Value};

pub(crate) fn match_position(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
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
    // Excel's older MATCH uses the sign, not the truncated modern mode.
    let (matching, order) = match setting(call, 2, 1.0)? {
        Ok(0.0) => (Matching::Wildcard, Order::Forward),
        Ok(n) if n > 0.0 => (Matching::ExactOrSmaller, Order::Ascending),
        Ok(_) => (Matching::ExactOrLarger, Order::Descending),
        Err(error) => return Ok(error),
    };
    map_keys(&keys, &mut |key| {
        Ok(match found(call, key, data.search(track, key, matching, order)?) {
            Ok(at) => Value::number(at as f64 + 1.0),
            Err(error) => error,
        })
    })
}

pub(crate) fn vhlookup(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let keys = call.value(0)?;
    if matches!(keys, Value::Error(_)) {
        return Ok(keys);
    }
    let data = match call.positions(1)? {
        Ok(data) => data,
        Err(error) => return Ok(error),
    };
    let control = call.value(2)?;
    let n = match number(call, &control, 2) {
        Ok(n) => n,
        Err(error) => return Ok(error),
    };
    if n < 1.0 {
        return Ok(fail(call, 2, "index_below_one"));
    }
    let vertical = call.name() == "VLOOKUP";
    let bound = if vertical { data.columns() } else { data.rows() };
    if n.trunc() >= bound as f64 + 1.0 {
        return Ok(call
            .fail(ErrorKind::Ref, "index_outside")
            .argument(3)
            .with(control)
            .into());
    }
    let index = n as usize - 1;
    let sorted = if call.len() <= 3 || call.is_omitted(3) {
        true
    } else {
        match call.value(3)? {
            Value::Literal(Literal::Boolean(flag)) => flag,
            Value::Empty => false,
            error @ Value::Error(_) => return Ok(error),
            _ => return Ok(fail(call, 3, "expected_boolean")),
        }
    };
    let (matching, order) = if sorted {
        (Matching::ExactOrSmaller, Order::Ascending)
    } else {
        (Matching::Wildcard, Order::Forward)
    };
    let track = if vertical { Track::Column(0) } else { Track::Row(0) };
    map_keys(
        &keys,
        &mut |key| match found(call, key, data.search(track, key, matching, order)?) {
            Ok(at) => {
                if vertical {
                    data.get(at, index)
                } else {
                    data.get(index, at)
                }
            }
            Err(error) => Ok(error),
        },
    )
}

pub(crate) fn lookup(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let keys = call.value(0)?;
    if matches!(keys, Value::Error(_)) {
        return Ok(keys);
    }
    let data = match call.positions(1)? {
        Ok(data) => data,
        Err(error) => return Ok(error),
    };
    if call.len() > 2 && !call.is_omitted(2) {
        let results = match call.positions(2)? {
            Ok(data) => data,
            Err(error) => return Ok(error),
        };
        let (Some(track), Some(result_track)) = (line(&data), line(&results)) else {
            return Ok(fail(call, 1, "expected_line"));
        };
        if data.len(track) != results.len(result_track) {
            return Ok(fail(call, 2, "mismatched_sizes"));
        }
        return map_keys(&keys, &mut |key| match found(
            call,
            key,
            data.search(track, key, Matching::ExactOrSmaller, Order::Ascending)?,
        ) {
            Ok(at) => match result_track {
                Track::Column(c) => results.get(at, c),
                Track::Row(r) => results.get(r, at),
            },
            Err(error) => Ok(error),
        });
    }
    let wide = data.columns() > data.rows();
    let track = if wide { Track::Row(0) } else { Track::Column(0) };
    map_keys(&keys, &mut |key| match found(
        call,
        key,
        data.search(track, key, Matching::ExactOrSmaller, Order::Ascending)?,
    ) {
        Ok(at) => {
            if wide {
                data.get(data.rows() - 1, at)
            } else {
                data.get(at, data.columns() - 1)
            }
        }
        Err(error) => Ok(error),
    })
}
