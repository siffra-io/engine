//! ERROR.TYPE: inspect errors at one List or Array level (FORMULAS.md).

use super::transform::transform;
use crate::error::EngineError;
use crate::eval::Call;
use crate::kinds::ErrorKind;
use crate::value::Value;

pub(crate) fn error_type(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let value = call.value(0)?;
    transform(call, &value, |value| inspect_scalar(call, value))
}

fn inspect_scalar(call: &Call<'_, '_>, value: &Value) -> Value {
    let Value::Error(error) = value else {
        return call
            .fail(ErrorKind::NotAvailable, "expected_error")
            .argument(1)
            .received(value)
            .with(value.clone())
            .into();
    };
    // Public formula results, independent of enum order and byte protocol tags.
    Value::number(match error.kind {
        ErrorKind::Null => 1.0,
        ErrorKind::Div0 => 2.0,
        ErrorKind::Value => 3.0,
        ErrorKind::Ref => 4.0,
        ErrorKind::Name => 5.0,
        ErrorKind::Num => 6.0,
        ErrorKind::NotAvailable => 7.0,
        ErrorKind::Spill => 9.0,
        ErrorKind::Calc => 14.0,
        ErrorKind::Cycle => 101.0,
    })
}
