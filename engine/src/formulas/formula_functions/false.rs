//! FALSE: the zero-argument boolean constant (Excel capture `false-constant`).

use crate::error::EngineError;
use crate::eval::Call;
use crate::value::Value;

pub(crate) fn r#false(_: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    Ok(Value::boolean(false))
}
