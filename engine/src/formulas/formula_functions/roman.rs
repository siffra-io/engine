//! R174: five numeric ROMAN forms and explicit Roman Text parsing.
use super::numeric::{finish, number};
use super::transform::transform;
use crate::{Call, EngineError, ErrorKind, Literal, Value};

fn encode(mut number: u32, form: usize) -> String {
    let values = [1000, 500, 100, 50, 10, 5, 1];
    let letters = ['M', 'D', 'C', 'L', 'X', 'V', 'I'];
    let mut text = String::new();
    for (index, &value) in values.iter().enumerate() {
        while number >= value {
            text.push(letters[index]);
            number -= value;
        }
        let classic = index + 2 - index % 2;
        if classic >= values.len() {
            continue;
        }
        let last = (classic + form).min(values.len() - 1);
        for smaller in (classic..=last).rev() {
            let difference = value - values[smaller];
            if number >= difference {
                text.push(letters[smaller]);
                text.push(letters[index]);
                number -= difference;
                break;
            }
        }
    }
    text
}

fn decode(text: &str) -> Option<f64> {
    if text.len() > 255 {
        return None;
    }
    let text = text.trim_matches(|c: char| c.is_ascii_whitespace());
    let (text, sign) = text.strip_prefix('-').map_or((text, 1.0), |text| (text, -1.0));
    if sign < 0.0 && text.is_empty() {
        return None;
    }
    let (mut maximum, mut result) = (0, 0);
    for ch in text.chars().rev() {
        let value = match ch.to_ascii_uppercase() {
            'M' => 1000,
            'D' => 500,
            'C' => 100,
            'L' => 50,
            'X' => 10,
            'V' => 5,
            'I' => 1,
            _ => return None,
        };
        result += if value < maximum { -value } else { value };
        maximum = maximum.max(value);
    }
    Some(result as f64 * sign)
}

pub(crate) fn roman(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let input = call.value(0)?;
    if matches!(input, Value::Error(_)) {
        return Ok(input);
    }
    let encoding = call.name() == "ROMAN";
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
    let form = if encoding && call.len() > 1 && !call.is_omitted(1) {
        let value = call.value(1)?;
        match number(call, &value, 1) {
            Ok(n) => n,
            Err(error) => return Ok(error),
        }
    } else {
        0.0
    };
    let form = form.trunc();
    if !(0.0..=4.0).contains(&form) {
        return Ok(call.fail(ErrorKind::Value, "invalid_roman_form").argument(2).into());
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
            if n.trunc() < 0.0 || n.trunc() > 3999.0 {
                return call
                    .fail(ErrorKind::Value, "roman_number_outside_domain")
                    .argument(1)
                    .with(value.clone())
                    .into();
            }
            Value::text(&encode(n as u32, form as usize))
        } else {
            let Value::Literal(Literal::Text(text)) = value else {
                return call
                    .fail(ErrorKind::Value, "expected_text")
                    .argument(1)
                    .received(value)
                    .into();
            };
            match decode(text) {
                Some(n) => finish(call, n),
                None => call
                    .fail(ErrorKind::Value, "invalid_roman_text")
                    .argument(1)
                    .with(value.clone())
                    .into(),
            }
        }
    })
}
