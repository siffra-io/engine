//! R148: formula metadata of a stored slot, or a range's first slot.

use crate::error::EngineError;
use crate::eval::{Call, Inspected};
use crate::kinds::ErrorKind;
use crate::value::Value;

pub(crate) fn isformula(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    match call.inspect(0)? {
        Inspected::Slot { formula } | Inspected::Range { formula } => Ok(Value::boolean(formula)),
        Inspected::NotReference => {
            if call.inspected_reference(0) {
                return Ok(call.fail(ErrorKind::Ref, "invalid_reference").argument(1).into());
            }
            let value = call.value(0)?;
            if matches!(value, Value::Error(_)) {
                return Ok(value);
            }
            Ok(call
                .fail(ErrorKind::Value, "expected_reference")
                .argument(1)
                .received(&value)
                .with(value)
                .into())
        }
    }
}
