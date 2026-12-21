//! TYPE classifies the whole value using public, storage-independent codes.

use crate::error::EngineError;
use crate::eval::Call;
use crate::value::{Literal, Value};

pub(crate) fn value_type(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let code = match call.value(0)? {
        Value::Empty | Value::Literal(Literal::Number(_)) => 1,
        Value::Literal(Literal::Text(_)) => 2,
        Value::Literal(Literal::Boolean(_)) => 4,
        Value::Error(_) => 16,
        Value::Array(_) => 64,
        Value::Literal(Literal::Date(_)) => 101,
        Value::Literal(Literal::Time(_)) => 102,
        Value::Literal(Literal::DateTime(_)) => 103,
        Value::Literal(Literal::Duration(_)) => 104,
        Value::List(_) => 105,
        Value::Object(_) => 106,
        Value::Table(_) => 107,
        Value::Grid(_) => 108,
        // R181: a function value, as Excel numbers it.
        Value::Function(_) => 128,
    };
    Ok(Value::number(f64::from(code)))
}
