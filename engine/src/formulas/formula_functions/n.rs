//! N converts basic scalar values, never dates or times; F1/F2 transforms.

use super::transform::transform;
use crate::error::EngineError;
use crate::eval::Call;
use crate::kinds::ErrorKind;
use crate::value::{Literal, Value};

pub(crate) fn n(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let value = call.value(0)?;
    transform(call, &value, |value| match value {
        Value::Empty | Value::Literal(Literal::Text(_)) => Value::number(0.0),
        Value::Literal(Literal::Boolean(boolean)) => Value::number(if *boolean { 1.0 } else { 0.0 }),
        Value::Literal(Literal::Number(_)) | Value::Error(_) => value.clone(),
        _ => call
            .fail(ErrorKind::Value, "expected_number")
            .argument(1)
            .received(value)
            .with(value.clone())
            .into(),
    })
}
