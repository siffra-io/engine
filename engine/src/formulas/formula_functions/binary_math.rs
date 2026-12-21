//! Numeric remainders, powers and logarithms, without coercion.

use super::numeric::with_settings;
use crate::error::EngineError;
use crate::eval::Call;
use crate::kinds::ErrorKind;
use crate::value::Value;

pub(crate) fn modulo(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    with_settings(call, &[0.0, 0.0], |n| {
        if n[1] == 0.0 {
            return Err(ErrorKind::Div0);
        }
        let remainder = n[0] % n[1];
        Ok(
            if remainder != 0.0 && remainder.is_sign_negative() != n[1].is_sign_negative() {
                remainder + n[1]
            } else {
                remainder
            },
        )
    })
}

pub(crate) fn quotient(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    with_settings(call, &[0.0, 0.0], |n| {
        if n[1] == 0.0 {
            Err(ErrorKind::Div0)
        } else {
            Ok((n[0] / n[1]).trunc())
        }
    })
}

pub(crate) fn power(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    with_settings(call, &[0.0, 0.0], |n| {
        if n[0] == 0.0 && n[1] <= 0.0 {
            Err(if n[1] == 0.0 { ErrorKind::Num } else { ErrorKind::Div0 })
        } else if n[0] < 0.0 && n[1].fract() != 0.0 {
            let root = 1.0 / n[1];
            if root.fract() == 0.0 && root.abs() % 2.0 == 1.0 {
                Ok(-(-n[0]).powf(n[1]))
            } else {
                Err(ErrorKind::Num)
            }
        } else {
            Ok(n[0].powf(n[1]))
        }
    })
}

pub(crate) fn log(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    with_settings(call, &[0.0, 10.0], |n| {
        if n[0] <= 0.0 || n[1] <= 0.0 {
            Err(ErrorKind::Num)
        } else if n[1] == 1.0 {
            Err(ErrorKind::Div0)
        } else {
            Ok(n[0].log(n[1]))
        }
    })
}
