//! NA: the zero-argument #N/A error constructor (R89).

use crate::error::EngineError;
use crate::eval::Call;
use crate::kinds::ErrorKind;
use crate::value::Value;

pub(crate) fn na(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    Ok(Value::error_at(ErrorKind::NotAvailable, call.eval.ctx.at))
}
