//! Decimal rounding, including Excel's saved 1.005 and 9.995 ties.

use super::numeric::{snap_integer, with_settings};
use crate::error::EngineError;
use crate::eval::Call;
use crate::value::Value;

// Shift the shortest decimal representation, rather than multiplying binary
// floats: 1.005 * 100 is below 100.5, while parsing "1.005e2" is exactly 100.5.
fn shift(number: f64, places: i32) -> f64 {
    let text = format!("{number:e}");
    let (mantissa, exponent) = text.split_once('e').expect("scientific number");
    let exponent: i32 = exponent.parse().expect("scientific exponent");
    format!("{mantissa}e{}", exponent + places)
        .parse()
        .expect("shifted number")
}

pub(super) fn decimal(number: f64, places: f64, round: fn(f64) -> f64, away: bool) -> f64 {
    if number == 0.0 {
        return 0.0;
    }
    let places = places.trunc();
    // Beyond these exponents, the result is unchanged or zero/overflow.
    if places > 324.0 {
        return number;
    }
    if places < -309.0 {
        return if away { f64::INFINITY } else { 0.0 };
    }
    let places = places as i32;
    let shifted = shift(number.abs(), places);
    if shifted.is_infinite() {
        return number;
    }
    let rounded = if shifted == 0.0 && away {
        1.0
    } else {
        round(snap_integer(shifted))
    };
    shift(rounded, -places).copysign(number)
}

pub(crate) fn round(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    with_settings(call, &[0.0, 0.0], |n| {
        Ok(decimal(
            n[0],
            n[1],
            |n| {
                if n < 4_503_599_627_370_496.0 {
                    (snap_integer(n * 2.0) / 2.0).round()
                } else {
                    n.round()
                }
            },
            false,
        ))
    })
}

pub(crate) fn rounddown(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    with_settings(call, &[0.0, 0.0], |n| Ok(decimal(n[0], n[1], f64::floor, false)))
}

pub(crate) fn roundup(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    with_settings(call, &[0.0, 0.0], |n| Ok(decimal(n[0], n[1], f64::ceil, true)))
}

pub(crate) fn trunc(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    rounddown(call)
}
