//! The ISO choice (R88): explicit scalar and whole-array text conversion.
use super::text_common::{TextBuffer, bad, number_arg, output};
use super::text_iso::iso;
use super::transform::transform;
use crate::{Call, EngineError, Literal, Value};

fn scalar(call: &Call<'_, '_>, value: &Value, strict: bool) -> Result<String, Value> {
    serialize(value, strict).map_err(|code| bad(call, 0, code))
}

/// Canonical scalar serialization, shared with requested grouping captions (R205).
/// It creates Text data without consulting display formats or locale.
pub(super) fn serialize(value: &Value, strict: bool) -> Result<String, &'static str> {
    let (text, quote) = match value {
        Value::Empty => (String::new(), false),
        Value::Error(e) => (e.kind.model_name().to_owned(), false),
        Value::Literal(Literal::Text(t)) => (t.to_string(), true),
        Value::Literal(value @ (Literal::Date(_) | Literal::Time(_) | Literal::DateTime(_) | Literal::Duration(_))) => {
            match iso(value) {
                Some(t) => (t, true),
                None => return Err("temporal_outside_iso_range"),
            }
        }
        Value::Literal(Literal::Number(n)) => (crate::formula_printer::number_text(*n), false),
        Value::Literal(Literal::Boolean(b)) => (if *b { "TRUE" } else { "FALSE" }.into(), false),
        _ => return Err("unsupported_text_conversion"),
    };
    Ok(if strict && quote {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text
    })
}
pub(crate) fn to_text(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let array = call.name() == "ARRAYTOTEXT";
    let input = if array { None } else { Some(call.value(0)?) };
    let format = match number_arg(call, 1, 0.0)? {
        Ok(n) if [0.0, 1.0].contains(&n.trunc()) => n.trunc(),
        Ok(_) => return Ok(bad(call, 1, "invalid_text_format")),
        Err(e) => return Ok(e),
    };
    if let Some(input) = input {
        return transform(call, &input, |value| match scalar(call, value, format == 1.0) {
            Ok(t) => output(call, t),
            Err(e) => e,
        });
    }
    let data = match call.positions(0)? {
        Ok(data) => data,
        Err(e) => return Ok(e),
    };
    let mut result = TextBuffer::new();
    if format == 1.0 {
        result.push("{").unwrap();
    }
    for r in 0..data.rows() {
        for c in 0..data.columns() {
            if (r > 0 || c > 0)
                && result
                    .push(if format == 0.0 {
                        ", "
                    } else if c == 0 {
                        ";"
                    } else {
                        ","
                    })
                    .is_err()
            {
                return Ok(bad(call, 0, "text_result_too_long"));
            }
            match scalar(call, &data.get(r, c)?, format == 1.0) {
                Ok(t) => {
                    if result.push(&t).is_err() {
                        return Ok(bad(call, 0, "text_result_too_long"));
                    }
                }
                Err(e) => return Ok(e),
            };
        }
    }
    if format == 1.0 && result.push("}").is_err() {
        return Ok(bad(call, 0, "text_result_too_long"));
    }
    Ok(output(call, result.finish()))
}
