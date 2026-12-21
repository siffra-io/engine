//! Joins use the existing ampersand representation and immediate items.
use super::text_common::{TextBuffer, bad, bool_arg, joined, output, text_arg};
use crate::{Call, EngineError, Literal, Value};

pub(crate) fn text_join(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let with_delimiter = call.name() == "TEXTJOIN";
    let delimiter = if with_delimiter {
        match text_arg(call, 0, "")? {
            Ok(t) => t,
            Err(e) => return Ok(e),
        }
    } else {
        String::new()
    };
    let ignore = if with_delimiter {
        match bool_arg(call, 1, false)? {
            Ok(b) => b,
            Err(e) => return Ok(e),
        }
    } else {
        true
    };
    let first = if with_delimiter { 2 } else { 0 };
    let mut result = TextBuffer::new();
    let mut seen = false;
    for argument in first..call.len() {
        // Positional reads retain gaps when ignore_empty is FALSE.
        let positions = match call.positions(argument)? {
            Ok(p) => p,
            Err(e) => return Ok(e),
        };
        for row in 0..positions.rows() {
            for column in 0..positions.columns() {
                let value = positions.get(row, column)?;
                if ignore && (value.is_empty() || matches!(&value,Value::Literal(Literal::Text(t))if t.is_empty())) {
                    continue;
                }
                let text = match joined(call, &value, argument) {
                    Ok(t) => t,
                    Err(e) => return Ok(e),
                };
                if (seen && result.push(&delimiter).is_err()) || result.push(&text).is_err() {
                    return Ok(bad(call, argument, "text_result_too_long"));
                }
                seen = true;
            }
        }
    }
    Ok(output(call, result.finish()))
}
