//! ISBLANK: only Empty is blank (FORMULAS.md); no scalar coercion.

use super::transform::transform;
use crate::error::EngineError;
use crate::eval::Call;
use crate::value::Value;

pub(crate) fn isblank(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let value = call.value(0)?;
    transform(call, &value, |value| Value::boolean(value.is_empty()))
}
