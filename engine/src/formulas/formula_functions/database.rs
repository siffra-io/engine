//! One typed selection path for the twelve database functions.
use super::aggregate::invalid;
use super::database_data::{DatabaseData, DatabaseFilter};
use super::dispersion::of_data;
use super::numeric::finish;
use super::statistics::mean;
use crate::{Call, EngineError, ErrorKind, Literal, Value};

pub(crate) fn database(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let data = match DatabaseData::read(call, 0)? {
        Ok(data) => data,
        Err(error) => return Ok(error),
    };
    let counted = matches!(call.name(), "DCOUNT" | "DCOUNTA");
    let field = if counted && call.is_omitted(1) {
        None
    } else {
        let field = call.value(1)?;
        match data.field(call, &field, 1) {
            Ok(column) => Some(column),
            Err(error) => return Ok(error),
        }
    };
    let criteria = match DatabaseData::read(call, 2)? {
        Ok(criteria) => criteria,
        Err(error) => return Ok(error),
    };
    let criteria = match DatabaseFilter::read(call, &data, &criteria) {
        Ok(criteria) => criteria,
        Err(error) => return Ok(error),
    };
    let mut selected = Vec::new();
    for row in 0..data.rows {
        match criteria.matches(call, &data, row) {
            Ok(true) => selected.push(row),
            Ok(false) => {}
            Err(error) => return Ok(error),
        }
    }
    let Some(field) = field else {
        return Ok(Value::number(selected.len() as f64));
    };
    if call.name() == "DGET" {
        return Ok(match selected.as_slice() {
            [] => call.fail(ErrorKind::Value, "no_matching_record").into(),
            [row] => match data.get(*row, field) {
                Value::Empty => call.fail(ErrorKind::Value, "empty_selected_field").into(),
                scalar @ (Value::Literal(_) | Value::Error(_)) => scalar,
                nested => super::criteria::unsupported(call, &nested, 0, "unsupported_nested_value"),
            },
            _ => call.fail(ErrorKind::Num, "multiple_matching_records").into(),
        });
    }
    let mut numbers = Vec::new();
    let mut count = 0;
    for row in selected {
        match data.get(row, field) {
            Value::Empty => {}
            Value::Literal(Literal::Number(n)) => {
                count += 1;
                if !counted {
                    numbers.push(n);
                }
            }
            Value::Literal(_) | Value::Error(_) if counted => {
                count += usize::from(call.name() == "DCOUNTA");
            }
            other => return Ok(invalid(call, other, 0)),
        }
    }
    Ok(match call.name() {
        "DCOUNT" | "DCOUNTA" => Value::number(count as f64),
        "DAVERAGE" if numbers.is_empty() => call.fail(ErrorKind::Div0, "no_selected_numbers").into(),
        "DAVERAGE" => finish(call, mean(&numbers)),
        "DMAX" => finish(call, numbers.into_iter().reduce(f64::max).unwrap_or(0.0)),
        "DMIN" => finish(call, numbers.into_iter().reduce(f64::min).unwrap_or(0.0)),
        "DPRODUCT" => finish(
            call,
            if numbers.is_empty() {
                0.0
            } else {
                numbers.iter().product()
            },
        ),
        "DSTDEV" => of_data(call, &numbers, "STDEV.S"),
        "DSTDEVP" => of_data(call, &numbers, "STDEV.P"),
        "DVAR" => of_data(call, &numbers, "VAR.S"),
        "DVARP" => of_data(call, &numbers, "VAR.P"),
        _ => finish(call, numbers.iter().sum()),
    })
}
