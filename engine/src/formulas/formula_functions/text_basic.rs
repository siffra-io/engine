//! Typed text transforms; positions count extended grapheme clusters.
use super::text_common::{MAX_TEXT, TextBuffer, bad, boundaries, number_arg, output, text, text_arg};
use super::text_pattern::{pattern, prefix, units};
use super::transform::transform_at;
use crate::{Call, EngineError, Literal, Value};
use unicode_segmentation::UnicodeSegmentation;

pub(crate) fn basic_text(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let name = call.name().to_owned();
    let input = call.value(0)?;
    if name == "T" {
        return super::transform::transform(call, &input, |value| match value {
            Value::Error(_) => value.clone(),
            Value::Literal(Literal::Text(t)) => output(call, t.to_string()),
            _ => Value::text(""),
        });
    }
    if !matches!(input, Value::List(_) | Value::Array(_))
        && let Err(error) = text(call, &input, 0)
    {
        return Ok(error);
    }
    let start = if matches!(name.as_str(), "MID" | "REPLACE") {
        let default = if call.is_omitted(1) { 0.0 } else { 1.0 };
        match number_arg(call, 1, default)? {
            Ok(n) => n,
            Err(e) => return Ok(e),
        }
    } else {
        1.0
    };
    let count = if matches!(name.as_str(), "LEFT" | "RIGHT" | "MID" | "REPLACE" | "REPT") {
        let index = if matches!(name.as_str(), "MID" | "REPLACE") {
            2
        } else {
            1
        };
        let default = if index < call.len() && call.is_omitted(index) {
            0.0
        } else {
            1.0
        };
        match number_arg(call, index, default)? {
            Ok(n) => n,
            Err(e) => return Ok(e),
        }
    } else {
        0.0
    };
    let setting = match name.as_str() {
        "EXACT" => Some(1),
        "REPLACE" => Some(3),
        "SUBSTITUTE" => Some(1),
        _ => None,
    };
    let extra = match setting {
        Some(i) => match text_arg(call, i, "")? {
            Ok(t) => t,
            Err(e) => return Ok(e),
        },
        None => String::new(),
    };
    let replacement = if name == "SUBSTITUTE" {
        match text_arg(call, 2, "")? {
            Ok(t) => t,
            Err(e) => return Ok(e),
        }
    } else {
        String::new()
    };
    let instance = if name == "SUBSTITUTE" && call.len() > 3 {
        match number_arg(call, 3, 0.0)? {
            Ok(n) if n >= 1.0 => Some(n.trunc() as usize),
            Ok(_) => return Ok(bad(call, 3, "invalid_instance")),
            Err(e) => return Ok(e),
        }
    } else {
        None
    };
    transform_at(call, &input, 0, |value| {
        let source = match text(call, value, 0) {
            Ok(t) => t,
            Err(e) => return e,
        };
        if matches!(name.as_str(), "LEFT" | "RIGHT" | "MID" | "REPLACE" | "REPT") && (count < 0.0 || start < 1.0) {
            return bad(call, 0, "invalid_text_position_or_count");
        }
        let result = match name.as_str() {
            "LEN" => return Value::number(source.graphemes(true).count() as f64),
            "EXACT" => return Value::boolean(source == extra),
            "LEFT" | "RIGHT" | "MID" | "REPLACE" => {
                let points = boundaries(source);
                let n = points.len() - 1;
                let count = (count.trunc() as usize).min(n);
                let from = match name.as_str() {
                    "LEFT" => 0,
                    "RIGHT" => n - count,
                    _ => (start.trunc() as usize).saturating_sub(1).min(n),
                };
                let end = from.saturating_add(count).min(n);
                if name == "REPLACE" {
                    let mut result = TextBuffer::new();
                    for part in [&source[..points[from]], extra.as_str(), &source[points[end]..]] {
                        if result.push(part).is_err() {
                            return bad(call, 0, "text_result_too_long");
                        }
                    }
                    result.finish()
                } else {
                    source[points[from]..points[end]].to_owned()
                }
            }
            "REPT" => {
                if source.is_empty() || count < 1.0 {
                    return Value::text("");
                }
                let count = count.trunc() as usize;
                let chars = source.graphemes(true).count();
                // Ordinary repeated strings have no merging boundary: reject growth before allocating.
                if source.repeat(2).graphemes(true).count() == 2 * chars && count > MAX_TEXT / chars {
                    return bad(call, 1, "text_result_too_long");
                }
                // Regional indicators pair across repetitions; bound them before reserving bytes too.
                if source.chars().all(|c| ('\u{1f1e6}'..='\u{1f1ff}').contains(&c))
                    && count > (MAX_TEXT * 2) / source.chars().count()
                {
                    return bad(call, 1, "text_result_too_long");
                }
                let Some(bytes) = source.len().checked_mul(count) else {
                    return bad(call, 1, "text_result_too_long");
                };
                let mut result = String::new();
                if result.try_reserve(bytes).is_err() {
                    return bad(call, 1, "text_result_too_long");
                }
                for _ in 0..count {
                    result.push_str(source);
                }
                result
            }
            "TRIM" => source
                .split(' ')
                .filter(|piece| !piece.is_empty())
                .collect::<Vec<_>>()
                .join(" "),
            "CLEAN" => source.chars().filter(|c| *c as u32 > 31).collect(),
            "UPPER" => source.to_uppercase(),
            "LOWER" => source.to_lowercase(),
            "PROPER" => {
                let mut first = true;
                let mut result = String::new();
                for ch in source.chars() {
                    if ch.is_alphabetic() {
                        if first {
                            result.extend(ch.to_uppercase());
                        } else {
                            result.extend(ch.to_lowercase());
                        }
                        first = false;
                    } else {
                        result.push(ch);
                        first = true;
                    }
                }
                result
            }
            "SUBSTITUTE" => {
                if extra.is_empty() {
                    source.to_owned()
                } else {
                    let mut result = TextBuffer::new();
                    let mut rest = source;
                    let mut found = 0;
                    while let Some(i) = rest.find(&extra) {
                        found += 1;
                        if result.push(&rest[..i]).is_err() {
                            return bad(call, 0, "text_result_too_long");
                        }
                        if result
                            .push(if instance.is_none() || instance == Some(found) {
                                &replacement
                            } else {
                                &extra
                            })
                            .is_err()
                        {
                            return bad(call, 0, "text_result_too_long");
                        }
                        rest = &rest[i + extra.len()..];
                    }
                    if result.push(rest).is_err() {
                        return bad(call, 0, "text_result_too_long");
                    }
                    result.finish()
                }
            }
            "ENCODEURL" => {
                let mut result = String::new();
                for byte in source.bytes() {
                    if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
                        result.push(byte as char);
                    } else {
                        use std::fmt::Write;
                        write!(&mut result, "%{byte:02X}").unwrap();
                    }
                }
                result
            }
            _ => unreachable!(),
        };
        output(call, result)
    })
}

pub(crate) fn find_text(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let needle = match text_arg(call, 0, "")? {
        Ok(t) => t,
        Err(e) => return Ok(e),
    };
    let input = call.value(1)?;
    if !matches!(input, Value::List(_) | Value::Array(_))
        && let Err(error) = text(call, &input, 1)
    {
        return Ok(error);
    }
    let default = if call.len() > 2 && call.is_omitted(2) { 0.0 } else { 1.0 };
    let start = match number_arg(call, 2, default)? {
        Ok(n) => n,
        Err(e) => return Ok(e),
    };
    let search = call.name() == "SEARCH";
    let parts = pattern(&needle, search, search);
    transform_at(call, &input, 1, |value| {
        let haystack = match text(call, value, 1) {
            Ok(t) => t,
            Err(e) => return e,
        };
        let units = units(haystack, search);
        if start < 1.0 || start.trunc() > units.len() as f64 + if search { 0.0 } else { 1.0 } {
            return bad(call, 2, "invalid_search_start");
        }
        for i in start.trunc() as usize - 1..=units.len() {
            if prefix(&units, &parts, i).is_some() {
                return Value::number((i + 1) as f64);
            }
        }
        bad(call, 0, "text_not_found")
    })
}
