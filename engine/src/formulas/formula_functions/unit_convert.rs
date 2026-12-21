//! R190: case-sensitive dimensional conversion. Unit data is local and immutable.
use super::numeric::{finish, number};
use super::text_common::text_arg;
use super::transform::transform;
use super::unit_data::UNITS;
use crate::{Call, EngineError, ErrorKind, Value};

const DECIMAL: &[(&str, f64)] = &[
    ("Y", 1e24),
    ("Z", 1e21),
    ("E", 1e18),
    ("P", 1e15),
    ("T", 1e12),
    ("G", 1e9),
    ("M", 1e6),
    ("k", 1e3),
    ("h", 1e2),
    ("da", 1e1),
    ("e", 1e1),
    ("d", 1e-1),
    ("c", 1e-2),
    ("m", 1e-3),
    ("u", 1e-6),
    ("n", 1e-9),
    ("p", 1e-12),
    ("f", 1e-15),
    ("a", 1e-18),
    ("z", 1e-21),
    ("y", 1e-24),
];
const BINARY: &[(&str, f64)] = &[
    ("Yi", (1u128 << 80) as f64),
    ("Zi", (1u128 << 70) as f64),
    ("Ei", (1u128 << 60) as f64),
    ("Pi", (1u128 << 50) as f64),
    ("Ti", (1u128 << 40) as f64),
    ("Gi", (1u128 << 30) as f64),
    ("Mi", (1u128 << 20) as f64),
    ("ki", 1024.0),
];

fn unit(name: &str) -> Option<(u8, f64, f64)> {
    if let Some(&(_, dimension, scale, origin, _, _, _)) = UNITS.iter().find(|u| u.0 == name) {
        return Some((dimension, scale, origin));
    }
    for (prefixes, binary) in [(DECIMAL, false), (BINARY, true)] {
        for (prefix, factor) in prefixes {
            let Some(rest) = name.strip_prefix(prefix) else {
                continue;
            };
            if let Some(&(_, dimension, scale, origin, decimal, bits, power)) = UNITS.iter().find(|u| u.0 == rest)
                && if binary { bits } else { decimal }
            {
                let factor = factor.powi(power);
                return Some((dimension, scale * factor, origin / factor));
            }
        }
    }
    None
}

pub(crate) fn convert(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let input = call.value(0)?;
    if !matches!(input, Value::List(_) | Value::Array(_))
        && let Err(error) = number(call, &input, 0)
    {
        return Ok(error);
    }
    let from = match text_arg(call, 1, "")? {
        Ok(t) => t,
        Err(error) => return Ok(error),
    };
    let to = match text_arg(call, 2, "")? {
        Ok(t) => t,
        Err(error) => return Ok(error),
    };
    let units = unit(&from).zip(unit(&to));
    transform(call, &input, |value| {
        let n = match number(call, value, 0) {
            Ok(n) => n,
            Err(error) => return error,
        };
        let Some(((from_kind, from_scale, from_origin), (to_kind, to_scale, to_origin))) = units else {
            return call.fail(ErrorKind::NotAvailable, "unknown_conversion_unit").into();
        };
        if from_kind != to_kind {
            return call
                .fail(ErrorKind::NotAvailable, "incompatible_conversion_units")
                .into();
        }
        // Subtract in the source units before scaling, preserving temperature
        // anchors such as 32 F = 0 C. Equal units and aliases retain the input.
        let answer = if from_scale == to_scale && from_origin == to_origin {
            n
        } else {
            (n - from_origin) * (from_scale / to_scale) + to_origin
        };
        finish(call, answer)
    })
}
