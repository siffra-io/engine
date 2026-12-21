//! IF selects lazy branch values using strict conditions (R136).

use super::alignment::{dimensions, item};
use super::conditional::{condition, whole_result};
use super::selection::assemble;
use crate::error::EngineError;
use crate::eval::Call;
use crate::value::{Literal, Value};

pub(crate) fn r#if(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let test = call.value(0)?;
    let at = call.eval.ctx.at;
    let Some((rows, columns)) = dimensions(&test) else {
        return match condition(&test, at)? {
            Ok(flag) => {
                let index = if flag { 1 } else { 2 };
                if index < call.len()
                    && let Some(place) = call.reference(index)?
                {
                    call.return_reference(place)
                } else {
                    whole_result(branch(call, flag)?)
                }
            }
            Err(error) => Ok(error),
        };
    };

    // Find which branches are needed before reading their values or dimensions.
    let (mut needs_true, mut needs_false) = (false, false);
    'scan: for row in 0..rows {
        for column in 0..columns {
            match item(&test, row, column) {
                Some(Value::Literal(Literal::Boolean(true))) => needs_true = true,
                Some(Value::Literal(Literal::Boolean(false)) | Value::Empty) => needs_false = true,
                _ => {}
            }
            if needs_true && needs_false {
                break 'scan;
            }
        }
    }
    let when_true = needs_true.then(|| branch(call, true)).transpose()?;
    let when_false = needs_false.then(|| branch(call, false)).transpose()?;

    assemble(call, &test, &[when_true, when_false], |value| {
        condition(value, at).map(|result| result.map(|flag| usize::from(!flag)))
    })
}

fn branch(call: &mut Call<'_, '_>, flag: bool) -> Result<Value, EngineError> {
    let index = if flag { 1 } else { 2 };
    if index < call.len() {
        call.value(index)
    } else {
        Ok(Value::boolean(flag))
    }
}

/// For an evaluator that works IF out itself (`eval_machine`): what a
/// one-value test picks, or the error it gives; None for a List or Array
/// test, which IF itself works out.
pub(crate) fn scalar_test(
    test: &Value,
    at: &crate::address::Address,
) -> Result<Option<Result<bool, Value>>, EngineError> {
    if dimensions(test).is_some() {
        return Ok(None);
    }
    condition(test, at).map(Some)
}

/// IF's answer from the branch it picked, as `r#if` gives it.
pub(crate) fn if_whole(value: Value) -> Result<Value, EngineError> {
    whole_result(value)
}
