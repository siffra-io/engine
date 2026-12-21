//! Explicit Windows-1252 and Unicode code points.
use super::numeric::number;
use super::text_common::{bad, output, text};
use super::transform::transform;
use crate::{Call, EngineError, ErrorKind, Value};

const C1: [char; 32] = [
    '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}', '\u{90}', '‘', '’',
    '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ',
];
pub(crate) fn text_code(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let input = call.value(0)?;
    transform(call, &input, |value| {
        if matches!(call.name(), "CHAR" | "UNICHAR") {
            let n = match number(call, value, 0) {
                Ok(n) => n.trunc(),
                Err(e) => return e,
            };
            if call.name() == "UNICHAR" && (55_296.0..57_344.0).contains(&n) {
                return call
                    .fail(ErrorKind::NotAvailable, "unicode_surrogate_code")
                    .argument(1)
                    .into();
            }
            let ch = if call.name() == "CHAR" && (1.0..=255.0).contains(&n) {
                Some(if (128.0..160.0).contains(&n) {
                    C1[n as usize - 128]
                } else {
                    char::from_u32(n as u32).unwrap()
                })
            } else if call.name() == "UNICHAR" && (1.0..=1_114_111.0).contains(&n) {
                char::from_u32(n as u32)
            } else {
                None
            };
            match ch {
                Some(ch) => output(call, ch.to_string()),
                None => bad(call, 0, "invalid_character_code"),
            }
        } else {
            let t = match text(call, value, 0) {
                Ok(t) => t,
                Err(e) => return e,
            };
            let Some(ch) = t.chars().next() else {
                return bad(call, 0, "empty_character_text");
            };
            Value::number(if call.name() == "UNICODE" {
                ch as u32
            } else if let Some(i) = C1.iter().position(|c| *c == ch) {
                i as u32 + 128
            } else if ch as u32 <= 255 {
                ch as u32
            } else {
                63
            } as f64)
        }
    })
}
