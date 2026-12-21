//! IFS checks condition/result pairs in order and reads selected arguments only.

use super::alignment::{dimensions, item};
use super::conditional::{Choices, condition, whole_result};
use crate::error::EngineError;
use crate::eval::Call;
use crate::kinds::ErrorKind;
use crate::value::Value;

pub(crate) fn ifs(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let at = call.eval.ctx.at;
    if !call.len().is_multiple_of(2) {
        return Ok(Value::error_at(ErrorKind::Value, at));
    }
    for index in (0..call.len()).step_by(2) {
        let test = call.value(index)?;
        if dimensions(&test).is_some() {
            return select_items(call, index, test);
        }
        match condition(&test, at)? {
            Ok(false) => {}
            Ok(true) => return whole_result(call.value(index + 1)?),
            Err(error) => return Ok(error),
        }
    }
    Ok(Value::error_at(ErrorKind::NotAvailable, at))
}

fn select_items(call: &mut Call<'_, '_>, first: usize, first_test: Value) -> Result<Value, EngineError> {
    let at = call.eval.ctx.at;
    let mut choices = Choices::new(&first_test)?;
    let mut first_test = Some(first_test);
    for index in (first..call.len()).step_by(2) {
        let test = match first_test.take() {
            Some(test) => test,
            None => call.value(index)?,
        };
        let pending = choices.select(
            |row, column| match item(&test, row, column) {
                Some(value) => condition(value, at),
                None => Ok(Err(Value::error_at(ErrorKind::NotAvailable, at))),
            },
            || call.value(index + 1),
        )?;
        if !pending {
            break;
        }
    }
    choices.finish(None, at)
}
