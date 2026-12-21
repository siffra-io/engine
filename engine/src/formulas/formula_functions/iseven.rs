//! ISEVEN: numeric parity, one level deep, without Text conversion (FORMULAS.md).

use super::transform::transform;
use crate::error::EngineError;
use crate::eval::Call;
use crate::kinds::ErrorKind;
use crate::value::{Literal, Value};

pub(crate) fn iseven(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let value = call.value(0)?;
    transform(call, &value, |value| match value {
        Value::Empty => Value::boolean(true),
        Value::Literal(Literal::Number(number)) => {
            // Excel COM cutoff probes: values just below an integer are nudged
            // by 1e-10 before truncation. Keep f64 throughout: casting to an
            // integer would saturate large finite Numbers and change parity.
            Value::boolean((number.abs() + 1e-10).trunc() % 2.0 == 0.0)
        }
        Value::Error(_) => value.clone(),
        _ => call
            .fail(ErrorKind::Value, "expected_number")
            .argument(1)
            .received(value)
            .with(value.clone())
            .into(),
    })
}
