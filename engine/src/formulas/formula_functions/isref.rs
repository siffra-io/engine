//! R148: inspect an address, independently of the value it holds.

use crate::error::EngineError;
use crate::eval::Call;
use crate::value::Value;

pub(crate) fn isref(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    Ok(Value::boolean(call.inspect(0)?.is_reference()))
}
