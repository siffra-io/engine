//! R208: four typed explicit parsers and three deliberately unavailable functions.
use super::numeric_text::{NumberSeparators, parse_number};
use super::text_common::{bad, text, text_arg};
use super::transform::transform;
use crate::calendar::{day, days_in_month};
use crate::{Call, EngineError, ErrorKind, Literal, Value};

fn digits(bytes: &[u8]) -> Option<u32> {
    bytes
        .iter()
        .try_fold(0, |n, c| c.is_ascii_digit().then(|| n * 10 + u32::from(c - b'0')))
}

fn iso_date(source: &str) -> Option<Value> {
    let source = source.trim_matches(' ').as_bytes();
    if source.len() != 10 || source[4] != b'-' || source[7] != b'-' {
        return None;
    }
    let (year, month, date) = (digits(&source[..4])?, digits(&source[5..7])?, digits(&source[8..])?);
    if !(1..=9999).contains(&year)
        || !(1..=12).contains(&month)
        || date == 0
        || date > days_in_month(i64::from(year), month)
    {
        return None;
    }
    Some(Value::Literal(Literal::Date(day(i64::from(year), month, date) as f64)))
}

fn iso_time(source: &str) -> Option<Value> {
    let source = source.trim_matches(' ').as_bytes();
    if !matches!(source.len(), 5 | 8) || source[2] != b':' || (source.len() == 8 && source[5] != b':') {
        return None;
    }
    let (hour, minute) = (digits(&source[..2])?, digits(&source[3..5])?);
    let second = if source.len() == 8 { digits(&source[6..])? } else { 0 };
    if hour >= 24 || minute >= 60 || second >= 60 {
        return None;
    }
    Some(Value::Literal(Literal::Time(f64::from(
        (hour * 3600 + minute * 60 + second) * 1000,
    ))))
}

pub(crate) fn parse_text(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let name = call.name().to_owned();
    let input = call.value(0)?;
    // Keep a scalar first argument's original error before inspecting settings.
    if !matches!(input, Value::List(_) | Value::Array(_))
        && let Err(error) = text(call, &input, 0)
    {
        return Ok(error);
    }
    let separators = if name == "NUMBERVALUE" {
        let decimal_default = if call.is_omitted(1) { "" } else { "." };
        let group_default = if call.is_omitted(2) { "" } else { "," };
        let decimal = match text_arg(call, 1, decimal_default)? {
            Ok(value) => value,
            Err(error) => return Ok(error),
        };
        let group = match text_arg(call, 2, group_default)? {
            Ok(value) => value,
            Err(error) => return Ok(error),
        };
        match NumberSeparators::new(&decimal, &group) {
            Some(value) => value,
            None => return Ok(bad(call, 2, "invalid_number_separators")),
        }
    } else {
        NumberSeparators::fixed()
    };
    transform(call, &input, |value| {
        let source = match text(call, value, 0) {
            Ok(value) => value,
            Err(error) => return error,
        };
        let (result, code) = match name.as_str() {
            "DATEVALUE" => (iso_date(source), "invalid_iso_date"),
            "TIMEVALUE" => (iso_time(source), "invalid_time_text"),
            _ => (
                parse_number(source, &separators).map(|n| Value::number(if n == 0.0 { 0.0 } else { n })),
                "invalid_numeric_text",
            ),
        };
        result.unwrap_or_else(|| bad(call, 0, code))
    })
}

pub(crate) fn unavailable_text(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    Ok(call.fail(ErrorKind::NotAvailable, "not_available_yet").into())
}
