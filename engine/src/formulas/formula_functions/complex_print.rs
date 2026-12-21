//! R215: complex coefficients have 15 significant digits, with one shared printer.
use super::complex_value::Complex;
use crate::{Call, ErrorKind, Value};

pub(super) fn output(call: &Call<'_, '_>, value: Complex) -> Value {
    if !value.finite() {
        return call.fail(ErrorKind::Num, "complex_domain_or_overflow").into();
    }
    let mut text = if value.re != 0.0 || value.im == 0.0 {
        coefficient(value.re)
    } else {
        String::new()
    };
    if value.im != 0.0 {
        if value.im.is_sign_negative() {
            text.push('-');
        } else if value.re != 0.0 {
            text.push('+');
        }
        if value.im.abs() != 1.0 {
            text.push_str(&coefficient(value.im.abs()));
        }
        text.push(value.suffix.unwrap_or('i'));
    }
    Value::text(&text)
}

fn coefficient(number: f64) -> String {
    if number == 0.0 {
        return "0".into();
    }
    let scientific = format!("{number:.14E}");
    let (mantissa, exponent) = scientific.split_once('E').unwrap();
    let exponent: i32 = exponent.parse().unwrap();
    let mantissa = mantissa.trim_end_matches('0').trim_end_matches('.');
    if !(-19..21).contains(&exponent) {
        return format!("{mantissa}E{}{exponent}", if exponent >= 0 { "+" } else { "" });
    }
    let negative = mantissa.starts_with('-');
    let digits = mantissa.trim_start_matches('-').replace('.', "");
    let position = exponent + 1;
    let mut result = if negative { "-".into() } else { String::new() };
    if position <= 0 {
        result.push_str("0.");
        result.push_str(&"0".repeat((-position) as usize));
        result.push_str(&digits);
    } else if position as usize >= digits.len() {
        result.push_str(&digits);
        result.push_str(&"0".repeat(position as usize - digits.len()));
    } else {
        let position = position as usize;
        result.push_str(&digits[..position]);
        result.push('.');
        result.push_str(&digits[position..]);
    }
    result
}
