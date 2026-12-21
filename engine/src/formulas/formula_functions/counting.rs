//! Classify scalars without conversion, including errors and empty Text.

use super::aggregate::invalid;
use crate::error::EngineError;
use crate::eval::Call;
use crate::eval_numbers::Numbers;
use crate::value::{Literal, Value};

pub(crate) fn count(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let count_all = call.name() == "COUNTA";
    let mut total = 0.0;
    for index in 0..call.len() {
        let (mut others, mut bad) = (0.0, None);
        call.summaries(
            index,
            &mut |numbers| {
                total += match numbers {
                    Numbers::Run(run) => run.len() as f64,
                    Numbers::Summary(summary) => f64::from(summary.count),
                };
            },
            &mut |value| match value {
                Value::Empty => {}
                // COUNT counts dates as it counts numbers.
                Value::Literal(Literal::Date(_)) => others += 1.0,
                Value::Literal(_) | Value::Error(_) => others += f64::from(count_all),
                _ if bad.is_none() => bad = Some(value.clone()),
                _ => {}
            },
        )?;
        if let Some(value) = bad {
            return Ok(invalid(call, value, index));
        }
        total += others;
    }
    Ok(Value::number(total))
}

pub(crate) fn count_blank(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let value = call.value(0)?;
    let (mut occupied, mut bad) = (0.0, None);
    let mut visit = |value: &Value| match value {
        Value::Empty => {}
        Value::Literal(_) | Value::Error(_) => occupied += 1.0,
        _ if bad.is_none() => bad = Some(value.clone()),
        _ => {}
    };
    let total = match &value {
        Value::List(list) => {
            for slot in list.iter() {
                visit(slot.value().unwrap_or(&Value::Empty));
            }
            list.len() as f64
        }
        Value::Array(array) => {
            for (_, slot) in array.filled_cells() {
                visit(slot.value().unwrap_or(&Value::Empty));
            }
            array.rows() as f64 * array.columns() as f64
        }
        other => {
            visit(other);
            1.0
        }
    };
    if let Some(value) = bad {
        return Ok(invalid(call, value, 0));
    }
    Ok(Value::number(total - occupied))
}
