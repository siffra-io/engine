//! R180: ISOMITTED(parameter) is TRUE for a LAMBDA parameter its
//! caller left out, or a LET name whose value was left empty. Anything else
//! is FALSE, and is never worked out.

use crate::error::EngineError;
use crate::eval::Call;
use crate::value::Value;

pub(crate) fn isomitted(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    Ok(Value::boolean(call.omitted_local(0)))
}
