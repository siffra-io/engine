//! Typed controls, grapheme boundaries and the approved output limit.
use super::numeric::number;
use crate::{Call, EngineError, ErrorKind, Literal, Value};
use unicode_segmentation::UnicodeSegmentation;

pub(super) const MAX_TEXT: usize = 32_767;

pub(super) struct TextBuffer {
    text: String,
    count: usize,
}
impl TextBuffer {
    pub(super) fn new() -> Self {
        Self {
            text: String::new(),
            count: 0,
        }
    }
    pub(super) fn push(&mut self, part: &str) -> Result<(), ()> {
        self.count = self.count.saturating_add(part.graphemes(true).count());
        self.text.push_str(part);
        if self.count > MAX_TEXT {
            self.count = self.text.graphemes(true).take(MAX_TEXT + 1).count();
            if self.count > MAX_TEXT {
                return Err(());
            }
        }
        Ok(())
    }
    pub(super) fn finish(self) -> String {
        self.text
    }
}

pub(super) fn bad(call: &Call<'_, '_>, argument: usize, code: &str) -> Value {
    call.fail(ErrorKind::Value, code).argument(argument as u32 + 1).into()
}
pub(super) fn text<'a>(call: &Call<'_, '_>, value: &'a Value, argument: usize) -> Result<&'a str, Value> {
    match value {
        Value::Empty => Ok(""),
        Value::Literal(Literal::Text(t)) => Ok(t),
        Value::Error(_) => Err(value.clone()),
        _ => Err(call
            .fail(ErrorKind::Value, "expected_text")
            .argument(argument as u32 + 1)
            .received(value)
            .into()),
    }
}
pub(super) fn text_arg(
    call: &mut Call<'_, '_>,
    index: usize,
    default: &str,
) -> Result<Result<String, Value>, EngineError> {
    if index >= call.len() || call.is_omitted(index) {
        return Ok(Ok(default.into()));
    }
    let value = call.value(index)?;
    Ok(text(call, &value, index).map(str::to_owned))
}
pub(super) fn number_arg(
    call: &mut Call<'_, '_>,
    index: usize,
    default: f64,
) -> Result<Result<f64, Value>, EngineError> {
    if index >= call.len() || call.is_omitted(index) {
        return Ok(Ok(default));
    }
    let value = call.value(index)?;
    Ok(number(call, &value, index))
}
pub(super) fn bool_arg(
    call: &mut Call<'_, '_>,
    index: usize,
    default: bool,
) -> Result<Result<bool, Value>, EngineError> {
    if index >= call.len() || call.is_omitted(index) {
        return Ok(Ok(default));
    }
    let value = call.value(index)?;
    Ok(match value {
        Value::Empty => Ok(false),
        Value::Literal(Literal::Boolean(b)) => Ok(b),
        Value::Error(_) => Err(value),
        _ => Err(bad(call, index, "expected_boolean")),
    })
}
pub(super) fn output(call: &Call<'_, '_>, text: String) -> Value {
    if text.graphemes(true).take(MAX_TEXT + 1).count() > MAX_TEXT {
        bad(call, 0, "text_result_too_long")
    } else {
        Value::text(&text)
    }
}
pub(super) fn boundaries(text: &str) -> Vec<usize> {
    text.grapheme_indices(true)
        .map(|(i, _)| i)
        .chain(std::iter::once(text.len()))
        .collect()
}
pub(super) fn joined(call: &Call<'_, '_>, value: &Value, index: usize) -> Result<String, Value> {
    match value {
        Value::Empty => Ok(String::new()),
        Value::Literal(Literal::Text(t)) => Ok(t.to_string()),
        Value::Literal(Literal::Number(n)) => Ok(crate::formula_printer::number_text(*n)),
        Value::Literal(Literal::Boolean(b)) => Ok(if *b { "TRUE" } else { "FALSE" }.into()),
        Value::Error(_) => Err(value.clone()),
        // R237: a date, time, datetime or duration says to use TEXT.
        Value::Literal(_) => Err(bad(call, index, crate::value::reasons::USE_TEXT)),
        _ => Err(bad(call, index, "unsupported_text_conversion")),
    }
}
