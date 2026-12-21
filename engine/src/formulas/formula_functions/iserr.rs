//! ISERR: errors except #N/A, at one List or Array level (FORMULAS.md).

use super::transform::transform;
use crate::error::EngineError;
use crate::eval::Call;
use crate::kinds::ErrorKind;
use crate::value::Value;

pub(crate) fn iserr(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let value = call.value(0)?;
    transform(call, &value, |value| {
        Value::boolean(matches!(value, Value::Error(error) if error.kind != ErrorKind::NotAvailable))
    })
}
