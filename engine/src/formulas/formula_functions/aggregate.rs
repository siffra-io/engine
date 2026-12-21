//! Reduce every numeric item, without coercion or recursive flattening.

use super::numeric::finish;
use crate::error::EngineError;
use crate::eval::Call;
use crate::eval_numbers::Numbers;
use crate::kinds::ErrorKind;
use crate::value::Value;

pub(super) fn invalid(call: &Call<'_, '_>, value: Value, argument: usize) -> Value {
    if matches!(value, Value::Error(_)) {
        return value;
    }
    call.fail(ErrorKind::Value, "expected_number")
        .argument((argument + 1) as u32)
        .received(&value)
        .with(value)
        .into()
}

pub(super) fn add_argument(
    call: &mut Call<'_, '_>,
    index: usize,
    total: &mut f64,
) -> Result<Option<Value>, EngineError> {
    let mut bad = None;
    call.summaries(
        index,
        &mut |numbers| match numbers {
            Numbers::Run(run) => *total += run.iter().sum::<f64>(),
            Numbers::Summary(summary) => *total += summary.sum,
        },
        &mut |value| {
            if bad.is_none() {
                bad = Some(value.clone());
            }
        },
    )?;
    Ok(bad.map(|value| invalid(call, value, index)))
}

pub(crate) fn sum(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let mut total = 0.0;
    for index in 0..call.len() {
        if let Some(error) = add_argument(call, index, &mut total)? {
            return Ok(error);
        }
    }
    Ok(finish(call, total))
}

fn fold(
    call: &mut Call<'_, '_>,
    identity: f64,
    term: fn(f64) -> f64,
    combine: fn(f64, f64) -> f64,
) -> Result<Value, EngineError> {
    let (mut total, mut seen) = (identity, false);
    for index in 0..call.len() {
        let mut bad = None;
        call.numbers(
            index,
            &mut |run| {
                for &number in run {
                    total = combine(total, term(number));
                    seen = true;
                }
            },
            &mut |value| {
                if bad.is_none() {
                    bad = Some(value.clone());
                }
            },
        )?;
        if let Some(value) = bad {
            return Ok(invalid(call, value, index));
        }
    }
    Ok(finish(call, if seen { total } else { 0.0 }))
}

pub(crate) fn product(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    fold(call, 1.0, |n| n, |a, b| a * b)
}

pub(crate) fn sumsq(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    fold(call, 0.0, |n| n * n, |a, b| a + b)
}
