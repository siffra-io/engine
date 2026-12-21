//! Datasets stay whole; only the queried value transforms.
use super::aggregate::invalid;
use super::decimal_round::decimal;
use super::numeric::{finish, number, with_settings};
use super::statistics::collect;
use super::transform::transform_at;
use crate::{Call, EngineError, ErrorKind, Value};

fn dataset(call: &mut Call<'_, '_>, index: usize) -> Result<Result<Vec<f64>, Value>, EngineError> {
    if index == 0 {
        return collect(call, 1);
    }
    let (mut data, mut bad) = (Vec::new(), None);
    call.numbers(index, &mut |run| data.extend_from_slice(run), &mut |value| {
        if bad.is_none() {
            bad = Some(value.clone());
        }
    })?;
    Ok(match bad {
        Some(value) => Err(invalid(call, value, index)),
        None => Ok(data),
    })
}

fn setting(call: &mut Call<'_, '_>, index: usize, default: f64) -> Result<Result<f64, Value>, EngineError> {
    if index >= call.len() || call.is_omitted(index) {
        return Ok(Ok(default));
    }
    let value = call.value(index)?;
    Ok(number(call, &value, index))
}

// A convex interpolation, avoiding an overflowing difference at opposite extremes.
fn interpolate(a: f64, b: f64, fraction: f64) -> f64 {
    if fraction == 0.0 {
        return a;
    }
    let difference = b - a;
    if difference.is_finite() {
        a + fraction * difference
    } else {
        (1.0 - fraction) * a + fraction * b
    }
}

pub(crate) fn percentile(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let mut data = match dataset(call, 0)? {
        Ok(data) => data,
        Err(error) => return Ok(error),
    };
    let mut k = match setting(call, 1, 0.0)? {
        Ok(k) => k,
        Err(error) => return Ok(error),
    };
    if k < 0.0 {
        return Ok(call
            .fail(ErrorKind::Num, "invalid_percentile_control")
            .argument(2)
            .into());
    }
    if call.name().starts_with("QUARTILE") {
        k = k.trunc() / 4.0;
    }
    let exclusive = call.name().ends_with("EXC");
    if data.is_empty() || !(0.0..=1.0).contains(&k) || (exclusive && (k == 0.0 || k == 1.0)) {
        return Ok(call.fail(ErrorKind::Num, "invalid_percentile_or_empty_data").into());
    }
    data.sort_by(f64::total_cmp);
    let position = if exclusive {
        k * (data.len() as f64 + 1.0) - 1.0
    } else {
        k * (data.len() - 1) as f64
    };
    if position < 0.0 || position > (data.len() - 1) as f64 {
        return Ok(call.fail(ErrorKind::Num, "percentile_outside_data").argument(2).into());
    }
    let lower = position.floor() as usize;
    Ok(finish(
        call,
        interpolate(
            data[lower],
            data[(lower + 1).min(data.len() - 1)],
            position - lower as f64,
        ),
    ))
}

pub(crate) fn rank(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let percent = call.name().starts_with("PERCENTRANK");
    let query_index = usize::from(percent);
    let input = call.value(query_index)?;
    if !matches!(input, Value::List(_) | Value::Array(_))
        && let Err(error) = number(call, &input, query_index)
    {
        return Ok(error);
    }
    let mut data = match dataset(call, usize::from(!percent))? {
        Ok(data) => data,
        Err(error) => return Ok(error),
    };
    let control = match setting(call, 2, if percent { 3.0 } else { 0.0 })? {
        Ok(n) => n,
        Err(error) => return Ok(error),
    };
    if percent && control.trunc() < 1.0 {
        return Ok(call.fail(ErrorKind::Num, "invalid_significance").argument(3).into());
    }
    data.sort_by(f64::total_cmp);
    transform_at(call, &input, query_index, |value| {
        let x = match number(call, value, query_index) {
            Ok(x) => x,
            Err(error) => return error,
        };
        if data.is_empty() {
            return call.fail(ErrorKind::NotAvailable, "no_numeric_values").into();
        }
        let lower = data.partition_point(|n| *n < x);
        let upper = data.partition_point(|n| *n <= x);
        if !percent {
            if lower == upper {
                return call
                    .fail(ErrorKind::NotAvailable, "rank_value_not_found")
                    .argument(1)
                    .with(value.clone())
                    .into();
            }
            let best = if control == 0.0 {
                data.len() - upper + 1
            } else {
                lower + 1
            };
            return finish(
                call,
                best as f64
                    + if call.name() == "RANK.AVG" {
                        (upper - lower - 1) as f64 / 2.0
                    } else {
                        0.0
                    },
            );
        }
        if lower == data.len() || (lower == 0 && upper == 0) {
            return call
                .fail(ErrorKind::NotAvailable, "percent_rank_outside_data")
                .argument(2)
                .with(value.clone())
                .into();
        }
        let position = if lower != upper {
            lower as f64
        } else {
            let (a, b) = (data[lower - 1], data[lower]);
            let fraction = if (b - a).is_finite() {
                (x - a) / (b - a)
            } else {
                (x / 2.0 - a / 2.0) / (b / 2.0 - a / 2.0)
            };
            (lower - 1) as f64 + fraction
        };
        let result = if data.len() == 1 {
            1.0
        } else if call.name().ends_with("EXC") {
            (position + 1.0) / (data.len() + 1) as f64
        } else {
            position / (data.len() - 1) as f64
        };
        finish(call, decimal(result, control, f64::floor, false))
    })
}

pub(crate) fn standardize(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    with_settings(call, &[0.0, 0.0, 0.0], |n| {
        if n[2] <= 0.0 {
            Err(ErrorKind::Num)
        } else {
            let delta = n[0] - n[1];
            Ok(if delta.is_finite() {
                delta / n[2]
            } else {
                n[0] / n[2] - n[1] / n[2]
            })
        }
    })
}
