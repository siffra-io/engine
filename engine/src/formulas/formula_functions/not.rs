//! NOT: strict conditions (R136), one level deep (R145, FORMULAS.md F1/F2).

use super::transform::try_transform;
use crate::error::EngineError;
use crate::eval::Call;
use crate::kinds::ErrorKind;
use crate::value::Value;

pub(crate) fn not(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let value = call.value(0)?;
    try_transform(call, &value, |value| {
        let condition = super::conditional::condition(value, call.eval.ctx.at)?;
        Ok(invert(call, value, &condition))
    })
}

fn invert(call: &Call<'_, '_>, value: &Value, condition: &Result<bool, Value>) -> Value {
    match condition {
        Ok(boolean) => Value::boolean(!boolean),
        Err(error) if matches!(value, Value::Error(_)) => error.clone(),
        Err(_) => call
            .fail(ErrorKind::Value, "expected_boolean")
            .argument(1)
            .received(value)
            .with(value.clone())
            .into(),
    }
}
