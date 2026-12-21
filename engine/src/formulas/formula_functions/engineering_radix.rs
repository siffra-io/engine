//! R190: bounded ten-digit two's-complement conversion, with explicit types.
use super::numeric::number;
use super::text_common::{number_arg, text};
use super::transform::transform;
use crate::{Call, EngineError, ErrorKind, Value};

fn base(name: &str) -> u32 {
    match name {
        "BIN" => 2,
        "OCT" => 8,
        "HEX" => 16,
        _ => 10,
    }
}

pub(crate) fn engineering_radix(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let input = call.value(0)?;
    let (from, to) = call.name().split_once('2').unwrap();
    let (from, to) = (base(from), base(to));
    if !matches!(input, Value::List(_) | Value::Array(_)) {
        let checked = if from == 10 {
            number(call, &input, 0).map(|_| ())
        } else {
            text(call, &input, 0).map(|_| ())
        };
        if let Err(error) = checked {
            return Ok(error);
        }
    }
    let padding = if to != 10 && call.len() > 1 && !call.is_omitted(1) {
        match number_arg(call, 1, 0.0)? {
            Ok(n) => Some(n.trunc()),
            Err(error) => return Ok(error),
        }
    } else {
        None
    };
    transform(call, &input, |value| {
        let bad = || call.fail(ErrorKind::Num, "invalid_base_conversion").argument(1).into();
        let n = if from == 10 {
            match number(call, value, 0) {
                Ok(n) => n.trunc(),
                Err(error) => return error,
            }
        } else {
            let digits = match text(call, value, 0) {
                Ok(t) => t,
                Err(error) => return error,
            };
            if digits.len() > 10 || !digits.chars().all(|c| c.is_ascii() && c.is_digit(from)) {
                return bad();
            }
            let n = if digits.is_empty() {
                0
            } else {
                u64::from_str_radix(digits, from).unwrap()
            };
            let limit = (from as u64).pow(10);
            if n >= limit / 2 {
                (n as i64 - limit as i64) as f64
            } else {
                n as f64
            }
        };
        if to == 10 {
            return Value::number(n);
        }
        if padding.is_some_and(|p| !(1.0..=10.0).contains(&p)) {
            return call.fail(ErrorKind::Num, "invalid_padding").argument(2).into();
        }
        let limit = (to as i64).pow(10);
        if n < -(limit as f64) / 2.0 || n > limit as f64 / 2.0 - 1.0 {
            return bad();
        }
        let encoded = if n < 0.0 { (limit + n as i64) as u64 } else { n as u64 };
        let digits = match to {
            2 => format!("{encoded:b}"),
            8 => format!("{encoded:o}"),
            _ => format!("{encoded:X}"),
        };
        let places = if n < 0.0 {
            10
        } else {
            padding.map_or(digits.len(), |p| p as usize)
        };
        if places < digits.len() {
            return call.fail(ErrorKind::Num, "invalid_padding").argument(2).into();
        }
        Value::text(&format!("{digits:0>places$}"))
    })
}
