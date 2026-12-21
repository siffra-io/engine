//! TRUE: the zero-argument boolean constant (Excel capture `true-constant`).

use crate::error::EngineError;
use crate::eval::Call;
use crate::value::Value;

pub(crate) fn r#true(_: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    Ok(Value::boolean(true))
}
