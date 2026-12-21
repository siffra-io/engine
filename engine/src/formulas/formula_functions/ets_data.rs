//! R213: typed, sorted timelines, duplicate aggregation and bounded gap completion.
use super::aggregate::invalid;
use super::numeric::number;
use super::paired_statistics::numeric;
use crate::{Call, EngineError, ErrorKind, Literal, Value};

pub(super) struct ForecastSeries {
    pub values: Vec<f64>,
    pub first: f64,
    pub step: f64,
    pub dates: bool,
}

pub(super) fn setting(call: &mut Call<'_, '_>, index: usize, default: f64) -> Result<Result<f64, Value>, EngineError> {
    if index >= call.len() || call.is_omitted(index) {
        return Ok(Ok(default));
    }
    let value = call.value(index)?;
    Ok(number(call, &value, index))
}

fn stamp(call: &Call<'_, '_>, value: Value, index: usize) -> Result<Option<(f64, bool)>, Value> {
    match value {
        Value::Empty => Ok(None),
        Value::Literal(Literal::Number(n)) if n.is_finite() => Ok(Some((n, false))),
        Value::Literal(Literal::Date(n)) if n.is_finite() && n.fract() == 0.0 => Ok(Some((n, true))),
        value => Err(invalid(call, value, index)),
    }
}

pub(super) fn target(call: &Call<'_, '_>, value: &Value, dates: bool) -> Result<f64, Value> {
    match stamp(call, value.clone(), 0)? {
        Some((n, kind)) if kind == dates => Ok(n),
        _ => Err(call
            .fail(ErrorKind::Value, "target_timeline_kind_mismatch")
            .argument(1)
            .into()),
    }
}

fn aggregate(mut values: Vec<f64>, method: u32) -> f64 {
    match method {
        2 | 3 => values.len() as f64,
        4 => values.iter().copied().fold(f64::NEG_INFINITY, f64::max),
        6 => values.iter().copied().fold(f64::INFINITY, f64::min),
        5 => {
            values.sort_unstable_by(f64::total_cmp);
            let middle = values.len() / 2;
            if values.len().is_multiple_of(2) {
                values[middle - 1] / 2.0 + values[middle] / 2.0
            } else {
                values[middle]
            }
        }
        _ => {
            let scale = values.iter().map(|v| v.abs()).fold(0.0, f64::max);
            if scale == 0.0 {
                return 0.0;
            }
            let divisor = if method == 1 { values.len() as f64 } else { 1.0 };
            (values.iter().map(|v| v / scale).sum::<f64>() / divisor) * scale
        }
    }
}

pub(super) fn read(
    call: &mut Call<'_, '_>,
    start: usize,
    completion: u32,
    method: u32,
) -> Result<Result<ForecastSeries, Value>, EngineError> {
    let ys = match call.positions(start)? {
        Ok(v) => v,
        Err(e) => return Ok(Err(e)),
    };
    let ts = match call.positions(start + 1)? {
        Ok(v) => v,
        Err(e) => return Ok(Err(e)),
    };
    let count = ys.rows() * ys.columns();
    if count != ts.rows() * ts.columns() {
        return Ok(Err(call
            .fail(ErrorKind::NotAvailable, "paired_position_count_mismatch")
            .into()));
    }
    let mut pairs = Vec::new();
    let mut dates = None;
    for i in 0..count {
        let y = match numeric(call, ys.get(i / ys.columns(), i % ys.columns())?, start) {
            Ok(v) => v,
            Err(e) => return Ok(Err(e)),
        };
        let t = match stamp(call, ts.get(i / ts.columns(), i % ts.columns())?, start + 1) {
            Ok(v) => v,
            Err(e) => return Ok(Err(e)),
        };
        if let Some((t, kind)) = t {
            if dates.is_some_and(|dates| dates != kind) {
                return Ok(Err(call.fail(ErrorKind::Num, "mixed_timeline_kinds").into()));
            }
            dates = Some(kind);
            if let Some(y) = y {
                pairs.push((t, y));
            }
        }
    }
    pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut times = Vec::new();
    let mut values = Vec::new();
    let mut index = 0;
    while index < pairs.len() {
        let time = pairs[index].0;
        let end = index + pairs[index..].iter().take_while(|p| p.0 == time).count();
        times.push(time);
        values.push(aggregate(pairs[index..end].iter().map(|p| p.1).collect(), method));
        index = end;
    }
    let fail = || call.fail(ErrorKind::Num, "invalid_forecast_timeline").into();
    if times.len() < 2 || values.iter().any(|v| !v.is_finite()) {
        return Ok(Err(fail()));
    }
    let minimum_gap = times.windows(2).map(|w| w[1] - w[0]).fold(f64::INFINITY, f64::min);
    let first = times[0];
    let span = times[times.len() - 1] - first;
    let intervals = (span / minimum_gap).round();
    if !intervals.is_finite() || intervals < 1.0 || intervals > crate::limits::ARRAY_ELEMENTS as f64 - 1.0 {
        return Ok(Err(fail()));
    }
    let size = intervals as usize + 1;
    if size < times.len() || (size - times.len()) as f64 > size as f64 * 0.3 {
        return Ok(Err(fail()));
    }
    // The smallest observed gap determines the slot count, but rounding
    // the differences individually can bias it low. Use the full span
    // to estimate the step before checking every observation's slot.
    let step = span / intervals;
    // When timestamps share a large origin, their original rounding can
    // exceed the rounding of the offsets. Keep this allowance well below
    // a slot even when the input precision is too coarse for subdivision.
    let quantization = if dates == Some(true) {
        0.0
    } else {
        (f64::EPSILON * first.abs().max(times[times.len() - 1].abs()) / step).min(1.0 / 64.0)
    };
    // A timeline generated by repeated additions can accumulate one
    // rounding error per slot. Bound that drift in units of the step.
    let tolerance = f64::EPSILON * (size as f64 / 2.0).max(32.0);
    let mut completed = Vec::with_capacity(size);
    for (i, &time) in times.iter().enumerate() {
        let offset = (time - first) / step;
        let position = offset.round() as usize;
        if position >= size
            || position < completed.len()
            || (offset - offset.round()).abs() > tolerance * offset.abs().max(1.0) + quantization
        {
            return Ok(Err(fail()));
        }
        while completed.len() < position {
            let value = if completion == 0 {
                0.0
            } else {
                let previous = ((times[i - 1] - first) / step).round() as usize;
                let weight = (completed.len() - previous) as f64 / (position - previous) as f64;
                (1.0 - weight) * values[i - 1] + weight * values[i]
            };
            completed.push(value);
        }
        completed.push(values[i]);
    }
    Ok(Ok(ForecastSeries {
        values: completed,
        first,
        step,
        dates: dates.unwrap_or(false),
    }))
}
