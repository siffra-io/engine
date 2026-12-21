//! R174: explicit radix conversion with typed input and scalar controls.
use super::numeric::number;
use super::transform::transform;
use crate::{Call, EngineError, ErrorKind, Literal, Value};

fn control(call: &mut Call<'_, '_>, index: usize, default: f64) -> Result<Result<f64, Value>, EngineError> {
    if index >= call.len() || call.is_omitted(index) {
        return Ok(Ok(default));
    }
    let value = call.value(index)?;
    Ok(number(call, &value, index))
}

pub(crate) fn radix(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let input = call.value(0)?;
    if matches!(input, Value::Error(_)) {
        return Ok(input);
    }
    let encoding = call.name() == "BASE";
    if !matches!(input, Value::List(_) | Value::Array(_)) {
        if encoding {
            if let Err(error) = number(call, &input, 0) {
                return Ok(error);
            }
        } else if !matches!(input, Value::Literal(Literal::Text(_))) {
            return Ok(call
                .fail(ErrorKind::Value, "expected_text")
                .argument(1)
                .received(&input)
                .into());
        }
    }
    let base = match control(call, 1, 0.0)? {
        Ok(n) => n.trunc(),
        Err(error) => return Ok(error),
    };
    if !(2.0..=36.0).contains(&base) {
        return Ok(call.fail(ErrorKind::Num, "invalid_radix").argument(2).into());
    }
    let padding = if encoding {
        match control(call, 2, 0.0)? {
            Ok(n) => n,
            Err(error) => return Ok(error),
        }
    } else {
        0.0
    };
    if padding < 0.0 || padding.trunc() > 255.0 {
        return Ok(call.fail(ErrorKind::Num, "invalid_padding").argument(3).into());
    }
    transform(call, &input, |value| {
        if matches!(value, Value::Error(_)) {
            return value.clone();
        }
        if encoding {
            let n = match number(call, value, 0) {
                Ok(n) => n,
                Err(error) => return error,
            };
            if !(0.0..9_007_199_254_740_992.0).contains(&n) {
                return call
                    .fail(ErrorKind::Num, "base_number_outside_domain")
                    .argument(1)
                    .with(value.clone())
                    .into();
            }
            let mut n = n as u64;
            let mut digits = Vec::new();
            loop {
                digits.push(b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ"[(n % base as u64) as usize]);
                n /= base as u64;
                if n == 0 {
                    break;
                }
            }
            while digits.len() < padding.trunc() as usize {
                digits.push(b'0');
            }
            digits.reverse();
            let text: String = digits.into_iter().map(char::from).collect();
            Value::text(&text)
        } else {
            let Value::Literal(Literal::Text(text)) = value else {
                return call
                    .fail(ErrorKind::Value, "expected_text")
                    .argument(1)
                    .received(value)
                    .into();
            };
            if text.len() > 255 {
                return call
                    .fail(ErrorKind::Value, "base_text_too_long")
                    .argument(1)
                    .with(value.clone())
                    .into();
            }
            let mut result = 0.0;
            let digits = text.trim_start_matches(|c: char| c.is_ascii_whitespace());
            let digits = if base == 16.0 {
                match digits.strip_prefix("0x").or_else(|| digits.strip_prefix("0X")) {
                    Some("") => {
                        return call
                            .fail(ErrorKind::Num, "invalid_base_text")
                            .argument(1)
                            .with(value.clone())
                            .into();
                    }
                    Some(digits) => digits,
                    None => digits,
                }
            } else {
                digits
            };
            for ch in digits.chars() {
                let Some(digit) = ch.to_digit(36).filter(|d| *d < base as u32) else {
                    return call
                        .fail(ErrorKind::Num, "invalid_base_text")
                        .argument(1)
                        .with(value.clone())
                        .into();
                };
                result = result * base + digit as f64;
                if !result.is_finite() {
                    return call
                        .fail(ErrorKind::Num, "numeric_domain_or_overflow")
                        .argument(1)
                        .into();
                }
            }
            Value::number(result)
        }
    })
}
