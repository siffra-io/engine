//! R207: native wall-clock values and explicit seeded randomness.
use super::numeric::number;
use super::random_numbers;
use super::transform::transform;
use crate::array::Array;
use crate::calendar::DAY_MS;
use crate::{Call, EngineError, ErrorKind, Literal, Slot, Value};

pub(crate) fn clock(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let Some(context) = call.eval.doc.calc.context else {
        return Ok(call.fail(ErrorKind::Num, "missing_recalculation_context").into());
    };
    let millis = context.local_millis();
    Ok(Value::Literal(if call.name() == "TODAY" {
        Literal::Date((millis / DAY_MS).floor())
    } else {
        Literal::DateTime(millis)
    }))
}

pub(crate) fn rand(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    Ok(match random_numbers::unit(call) {
        Ok(value) => Value::number(value),
        Err(error) => error,
    })
}

pub(crate) fn rand_between(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let input = call.value(0)?;
    if !matches!(input, Value::List(_) | Value::Array(_))
        && let Err(error) = number(call, &input, 0)
    {
        return Ok(error);
    }
    let upper = call.value(1)?;
    let upper = match number(call, &upper, 1) {
        Ok(value) => value,
        Err(error) => return Ok(error),
    };
    transform(call, &input, |value| {
        let lower = match number(call, value, 0) {
            Ok(value) => value,
            Err(error) => return error,
        };
        if lower > upper {
            return call.fail(ErrorKind::Num, "reversed_random_bounds").into();
        }
        let first = lower.ceil();
        // Captured RANDBETWEEN rounds narrow ordered intervals up, even if
        // their only integer is just beyond the original upper endpoint.
        let last = upper.floor().max(first);
        match random_numbers::integer(call, first, last) {
            Ok(value) => Value::number(value),
            Err(error) => error,
        }
    })
}

pub(crate) fn rand_array(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let mut numbers = [1.0, 1.0, 0.0, 1.0];
    for (index, output) in numbers.iter_mut().enumerate().take(call.len()) {
        if !call.is_omitted(index) {
            let value = call.value(index)?;
            *output = match number(call, &value, index) {
                Ok(value) => value,
                Err(error) => return Ok(error),
            };
        }
    }
    let whole = if call.len() > 4 && !call.is_omitted(4) {
        let value = call.value(4)?;
        match value {
            Value::Literal(Literal::Boolean(value)) => value,
            Value::Error(_) => return Ok(value),
            value => {
                return Ok(call
                    .fail(ErrorKind::Value, "expected_boolean")
                    .argument(5)
                    .received(&value)
                    .into());
            }
        }
    } else {
        false
    };
    let [rows, columns, lower, upper] = numbers;
    // Counts are whole first, so RANDARRAY(-0.5) is RANDARRAY(0), not a
    // negative size.
    let (rows, columns) = (rows.trunc(), columns.trunc());
    if rows < 0.0 || columns < 0.0 {
        return Ok(call.fail(ErrorKind::Value, "negative_dimensions").into());
    }
    if rows == 0.0 || columns == 0.0 {
        return Ok(call.fail(ErrorKind::Calc, "empty_array_result").into());
    }
    if lower >= upper || (whole && (lower.fract() != 0.0 || upper.fract() != 0.0)) {
        return Ok(call.fail(ErrorKind::Value, "invalid_random_array_bounds").into());
    }
    let mut array = Array::new(rows as usize, columns as usize)?;
    for row in 0..array.rows() {
        for column in 0..array.columns() {
            let answer = if whole {
                random_numbers::integer(call, lower, upper)
            } else {
                random_numbers::real(call, lower, upper)
            };
            let value = match answer {
                Ok(value) => Value::number(value),
                Err(error) => return Ok(error),
            };
            array.set(row, column, Slot::new(value))?;
        }
    }
    Ok(array.into())
}
