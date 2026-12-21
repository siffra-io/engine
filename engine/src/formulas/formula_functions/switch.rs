//! SWITCH matches cases in order using Grid equality.

use super::alignment::{dimensions, item};
use super::conditional::{Choices, condition, whole_result};
use crate::address::Address;
use crate::error::EngineError;
use crate::eval::Call;
use crate::formula::Infix;
use crate::kinds::ErrorKind;
use crate::ops;
use crate::value::Value;

pub(crate) fn switch(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let at = call.eval.ctx.at;
    let expression = call.value(0)?;
    let mut choices = None;
    if dimensions(&expression).is_some() {
        let mut positions = Choices::new(&expression)?;
        if !positions.check_input(|row, column| comparable(at_position(&expression, row, column, at)?, at))? {
            return positions.finish(None, at);
        }
        choices = Some(positions);
    } else if let Err(error) = comparable(&expression, at) {
        return Ok(error);
    }

    // After the expression, an odd argument count leaves a trailing default.
    let has_default = call.len().is_multiple_of(2);
    let end = call.len() - usize::from(has_default);
    for index in (1..end).step_by(2) {
        let case = call.value(index)?;
        if choices.is_some() || dimensions(&case).is_some() {
            let positions = match choices {
                Some(ref mut positions) => positions,
                None => choices.insert(Choices::new(&case)?),
            };
            let pending = positions.select(
                |row, column| {
                    let values = at_position(&expression, row, column, at)
                        .and_then(|expression| at_position(&case, row, column, at).map(|case| (expression, case)));
                    match values {
                        Ok((expression, case)) => matches_case(expression, case, at),
                        Err(error) => Ok(Err(error)),
                    }
                },
                || call.value(index + 1),
            )?;
            if !pending {
                return positions.finish(None, at);
            }
        } else {
            match matches_case(&expression, &case, at)? {
                Ok(true) => return whole_result(call.value(index + 1)?),
                Ok(false) => {}
                Err(error) => return Ok(error),
            }
        }
    }
    let default = has_default.then(|| call.value(end)).transpose()?;
    match choices {
        Some(positions) => positions.finish(default.as_ref(), at),
        None => whole_result(default.unwrap_or_else(|| Value::error_at(ErrorKind::NotAvailable, at))),
    }
}

fn at_position<'a>(value: &'a Value, row: usize, column: usize, at: &Address) -> Result<&'a Value, Value> {
    item(value, row, column).ok_or_else(|| Value::error_at(ErrorKind::NotAvailable, at))
}

fn comparable(value: &Value, at: &Address) -> Result<(), Value> {
    match value {
        Value::Empty | Value::Literal(_) => Ok(()),
        Value::Error(_) => Err(value.clone()),
        _ => Err(Value::error_at(ErrorKind::Value, at)),
    }
}

fn matches_case(expression: &Value, case: &Value, at: &Address) -> Result<Result<bool, Value>, EngineError> {
    if let Err(error) = comparable(expression, at).and_then(|()| comparable(case, at)) {
        return Ok(Err(error));
    }
    condition(&ops::binary(Infix::Equal, expression.clone(), case.clone(), at)?, at)
}
