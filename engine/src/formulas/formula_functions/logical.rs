//! Shared reduction for eagerly evaluated Boolean conditions (R136).

use super::conditional::condition;
use crate::error::EngineError;
use crate::eval::Call;
use crate::kinds::ErrorKind;
use crate::value::Value;

pub(super) fn reduce(call: &mut Call<'_, '_>, combine: impl Fn(bool, bool) -> bool) -> Result<Value, EngineError> {
    let mut result = None;
    for index in 0..call.len() {
        let value = call.value(index)?;
        let error = match &value {
            Value::List(list) => reduce_values(
                list.iter().map(|slot| slot.value().unwrap_or(&Value::Empty)),
                &mut result,
                call,
                index,
                &combine,
            ),
            Value::Array(array) => {
                // One FALSE accounts for all gaps. Error order comes from the filled slots.
                let gap = (array.filled() < array.rows() * array.columns()).then_some(&Value::Empty);
                let values = array
                    .filled_cells()
                    .map(|(_, slot)| slot.value().unwrap_or(&Value::Empty));
                reduce_values(values.chain(gap), &mut result, call, index, &combine)
            }
            scalar => reduce_values([scalar], &mut result, call, index, &combine),
        }?;
        if let Some(error) = error {
            return Ok(error);
        }
    }
    Ok(result.map_or_else(|| call.fail(ErrorKind::Value, "no_conditions").into(), Value::boolean))
}

fn reduce_values<'a>(
    values: impl IntoIterator<Item = &'a Value>,
    result: &mut Option<bool>,
    call: &Call<'_, '_>,
    argument: usize,
    combine: &impl Fn(bool, bool) -> bool,
) -> Result<Option<Value>, EngineError> {
    for value in values {
        match condition(value, call.eval.ctx.at)? {
            Ok(flag) => *result = Some(result.map_or(flag, |current| combine(current, flag))),
            Err(error) if matches!(value, Value::Error(_)) => return Ok(Some(error)),
            Err(_) => {
                return Ok(Some(
                    call.fail(ErrorKind::Value, "expected_boolean")
                        .argument((argument + 1) as u32)
                        .received(value)
                        .with(value.clone())
                        .into(),
                ));
            }
        }
    }
    Ok(None)
}
