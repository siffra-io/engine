//! R136: strict numeric statistics using the existing sparse read API.

use super::aggregate::invalid;
use super::numeric::finish;
use crate::error::EngineError;
use crate::eval::Call;
use crate::eval_numbers::Numbers;
use crate::kinds::ErrorKind;
use crate::value::{Literal, Value};

pub(super) fn visit_numbers(
    call: &mut Call<'_, '_>,
    index: usize,
    visit: &mut dyn FnMut(&[f64]),
) -> Result<Option<Value>, EngineError> {
    let mut bad = None;
    call.numbers(index, visit, &mut |value| {
        if bad.is_none() {
            bad = Some(value.clone());
        }
    })?;
    Ok(bad.map(|value| invalid(call, value, index)))
}

pub(super) fn collect(call: &mut Call<'_, '_>, arguments: usize) -> Result<Result<Vec<f64>, Value>, EngineError> {
    let mut data = Vec::new();
    for index in 0..arguments {
        if let Some(error) = visit_numbers(call, index, &mut |run| data.extend_from_slice(run))? {
            return Ok(Err(error));
        }
    }
    Ok(Ok(data))
}

/// Preserve ordinary arithmetic, scaling only if its temporary sum overflows.
pub(super) fn mean(data: &[f64]) -> f64 {
    let sum = data.iter().sum::<f64>();
    if sum.is_finite() {
        return sum / data.len() as f64;
    }
    let scale = data.iter().map(|n| n.abs()).fold(0.0, f64::max);
    (data.iter().map(|n| n / scale).sum::<f64>() / data.len() as f64) * scale
}

pub(crate) fn summary(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let (mut count, mut sum, mut min, mut max) = (0.0, 0.0, f64::INFINITY, f64::NEG_INFINITY);
    let (mut dates, mut first, mut last) = (0.0, f64::INFINITY, f64::NEG_INFINITY);
    let average = call.name() == "AVERAGE";
    for index in 0..call.len() {
        let mut bad = None;
        call.summaries(
            index,
            &mut |numbers| match numbers {
                Numbers::Run(run) => {
                    count += run.len() as f64;
                    for &number in run {
                        sum += number;
                        min = min.min(number);
                        max = max.max(number);
                    }
                }
                Numbers::Summary(summary) => {
                    count += f64::from(summary.count);
                    sum += summary.sum;
                    min = min.min(summary.min);
                    max = max.max(summary.max);
                }
            },
            &mut |value| match value {
                // MIN and MAX take dates.
                Value::Literal(Literal::Date(day)) if !average => {
                    dates += 1.0;
                    first = first.min(*day);
                    last = last.max(*day);
                }
                _ if bad.is_none() => bad = Some(value.clone()),
                _ => {}
            },
        )?;
        if let Some(value) = bad {
            return Ok(invalid(call, value, index));
        }
    }
    if dates > 0.0 {
        // Dates and numbers are different kinds (R136): they have no order.
        if count > 0.0 {
            return Ok(call.fail(ErrorKind::Value, "mixed_kinds").into());
        }
        let day = if call.name() == "MIN" { first } else { last };
        return Ok(Value::Literal(Literal::Date(day)));
    }
    if count == 0.0 {
        return Ok(if call.name() == "AVERAGE" {
            call.fail(ErrorKind::Div0, "no_numeric_values").into()
        } else {
            Value::number(0.0)
        });
    }
    if call.name() == "AVERAGE" && !sum.is_finite() {
        return Ok(match collect(call, call.len())? {
            Ok(data) => finish(call, mean(&data)),
            Err(error) => error,
        });
    }
    Ok(finish(
        call,
        match call.name() {
            "AVERAGE" => sum / count,
            "MIN" => min,
            _ => max,
        },
    ))
}
