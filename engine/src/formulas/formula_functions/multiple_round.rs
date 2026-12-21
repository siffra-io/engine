//! Rounding to a multiple; legacy signs and .MATH modes differ.

use super::numeric::{snap_integer, with_settings};
use crate::error::EngineError;
use crate::eval::Call;
use crate::kinds::ErrorKind;
use crate::value::Value;

fn directed(number: f64, significance: f64, round: fn(f64) -> f64) -> f64 {
    let quotient = number / significance;
    // A nonzero ratio can underflow to signed zero. Its direction still
    // decides whether ceil/floor moves one multiple or stays at zero.
    let quotient = if quotient == 0.0 && number != 0.0 {
        0.5_f64.copysign(quotient)
    } else {
        snap_integer(quotient)
    };
    round(quotient) * significance
}

pub(crate) fn mround(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    with_settings(call, &[0.0, 0.0], |n| {
        if n[0] == 0.0 || n[1] == 0.0 {
            return Ok(0.0);
        }
        if n[0].is_sign_negative() != n[1].is_sign_negative() {
            return Err(ErrorKind::Num);
        }
        // Do not nudge midpoints: Excel's 6.05/0.1 and 7.25/0.1 captures differ.
        Ok((n[0] / n[1]).round() * n[1])
    })
}

pub(crate) fn ceiling(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    with_settings(call, &[0.0, 0.0], |n| {
        if n[0] == 0.0 || n[1] == 0.0 {
            return Ok(0.0);
        }
        if n[0] > 0.0 && n[1] < 0.0 {
            return Err(ErrorKind::Num);
        }
        Ok(directed(n[0], n[1], f64::ceil))
    })
}

pub(crate) fn floor(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    with_settings(call, &[0.0, 0.0], |n| {
        if n[0] == 0.0 {
            return Ok(0.0);
        }
        if n[1] == 0.0 {
            return Err(ErrorKind::Div0);
        }
        if n[0] > 0.0 && n[1] < 0.0 {
            return Err(ErrorKind::Num);
        }
        Ok(directed(n[0], n[1], f64::floor))
    })
}

pub(crate) fn ceiling_math(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let omitted = call.is_omitted(1);
    with_settings(call, &[0.0, 1.0, 0.0], |n| {
        let significance = if omitted { 1.0 } else { n[1].abs() };
        if n[0] == 0.0 || significance == 0.0 {
            return Ok(0.0);
        }
        let round = if n[0] < 0.0 && n[2] != 0.0 {
            f64::floor
        } else {
            f64::ceil
        };
        Ok(directed(n[0], significance, round))
    })
}

pub(crate) fn floor_math(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let omitted = call.is_omitted(1);
    with_settings(call, &[0.0, 1.0, 0.0], |n| {
        let significance = if omitted { 1.0 } else { n[1].abs() };
        if n[0] == 0.0 || significance == 0.0 {
            return Ok(0.0);
        }
        let round = if n[0] < 0.0 && n[2] != 0.0 {
            f64::ceil
        } else {
            f64::floor
        };
        Ok(directed(n[0], significance, round))
    })
}
