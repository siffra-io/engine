//! R209: ADDRESS uses the engine's A1 spelling and name quoting.
use super::reference::setting;
use crate::error::EngineError;
use crate::eval::Call;
use crate::kinds::ErrorKind;
use crate::value::{Literal, Value};

pub(crate) fn address(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let row = match setting(call, 0, 0.)? {
        Ok(v) => v,
        Err(e) => return Ok(e),
    };
    let column = match setting(call, 1, 0.)? {
        Ok(v) => v,
        Err(e) => return Ok(e),
    };
    let absolute = match setting(call, 2, 1.)? {
        Ok(v) => v,
        Err(e) => return Ok(e),
    };
    if row < 1.
        || row > f64::from(crate::limits::GRID_ROWS)
        || column < 1.
        || column > f64::from(crate::limits::GRID_COLUMNS)
        || !(1. ..=4.).contains(&absolute)
    {
        return Ok(call.fail(ErrorKind::Value, "invalid_address_position").into());
    }
    if call.len() > 3 && !call.is_omitted(3) {
        let value = call.value(3)?;
        match value {
            Value::Literal(Literal::Boolean(true)) => {}
            Value::Error(_) => return Ok(value),
            Value::Literal(Literal::Boolean(false)) => {
                return Ok(call.fail(ErrorKind::Value, "r1c1_unsupported").into());
            }
            _ => {
                return Ok(call
                    .fail(ErrorKind::Value, "expected_boolean")
                    .argument(4)
                    .received(&value)
                    .into());
            }
        }
    }
    let mut text = String::new();
    if call.len() > 4 && !call.is_omitted(4) {
        let value = call.value(4)?;
        match value {
            Value::Literal(Literal::Text(name)) => {
                text.push_str(&crate::formula_printer::quote_name(&name));
                text.push('!');
            }
            Value::Error(_) => return Ok(value),
            _ => {
                return Ok(call
                    .fail(ErrorKind::Value, "expected_text")
                    .argument(5)
                    .received(&value)
                    .into());
            }
        }
    }
    if absolute == 1. || absolute == 3. {
        text.push('$');
    }
    text.push_str(&crate::address::column_letters(column as u32 - 1));
    if absolute == 1. || absolute == 2. {
        text.push('$');
    }
    text.push_str(&(row as u32).to_string());
    Ok(Value::text(&text))
}
