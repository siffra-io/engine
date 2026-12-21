//! ISNONTEXT: every scalar except Text, at one container level (FORMULAS.md).

use super::transform::transform;
use crate::error::EngineError;
use crate::eval::Call;
use crate::value::{Literal, Value};

pub(crate) fn isnontext(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let value = call.value(0)?;
    transform(call, &value, |value| {
        Value::boolean(!matches!(value, Value::Literal(Literal::Text(_))))
    })
}
