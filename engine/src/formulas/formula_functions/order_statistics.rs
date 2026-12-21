//! R136/R89: median, rank selection and symmetric trimming.

use super::numeric::{finish, number};
use super::statistics::{collect, mean};
use crate::error::EngineError;
use crate::eval::Call;
use crate::kinds::ErrorKind;
use crate::value::Value;

pub(crate) fn ordered(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let median = call.name() == "MEDIAN";
    let mut data = match collect(call, if median { call.len() } else { 1 })? {
        Ok(data) => data,
        Err(error) => return Ok(error),
    };
    let control = if median {
        0.0
    } else {
        let value = call.value(1)?;
        match number(call, &value, 1) {
            Ok(number) => number,
            Err(error) => return Ok(error),
        }
    };
    if data.is_empty() {
        return Ok(call.fail(ErrorKind::Num, "no_numeric_values").into());
    }
    data.sort_by(f64::total_cmp);
    let count = data.len();
    let result = match call.name() {
        "MEDIAN" if count.is_multiple_of(2) => {
            let (a, b) = (data[count / 2 - 1], data[count / 2]);
            a.midpoint(b)
        }
        "MEDIAN" => data[count / 2],
        "TRIMMEAN" if (0.0..1.0).contains(&control) => {
            let trim = (count as f64 * control / 2.0).floor() as usize;
            let kept = &data[trim..count - trim];
            mean(kept)
        }
        "LARGE" | "SMALL" if control >= 1.0 && control <= count as f64 => {
            // Independent Excel captures distinguish LARGE's ceil from SMALL's truncation.
            let index = if call.name() == "LARGE" {
                count - control.ceil() as usize
            } else {
                control as usize - 1
            };
            data[index]
        }
        _ => {
            return Ok(call
                .fail(ErrorKind::Num, "invalid_statistic_control")
                .argument(2)
                .with(Value::number(control))
                .into());
        }
    };
    Ok(finish(call, result))
}
