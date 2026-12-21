//! One-input numeric functions, using the shared typed Transform.

use super::numeric::unary;
use crate::error::EngineError;
use crate::eval::Call;
use crate::value::Value;

pub(crate) fn abs(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    unary(call, f64::abs)
}

pub(crate) fn sign(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    unary(call, |n| if n == 0.0 { 0.0 } else { n.signum() })
}

pub(crate) fn int(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    unary(call, f64::floor)
}

pub(crate) fn even(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    unary(call, |n| ((n.abs() / 2.0).ceil() * 2.0).copysign(n))
}

pub(crate) fn odd(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    unary(call, |n| {
        let odd = (n.abs() / 2.0 - 0.5).ceil() * 2.0 + 1.0;
        if n < 0.0 { -odd } else { odd }
    })
}

pub(crate) fn sqrt(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    unary(call, f64::sqrt)
}

pub(crate) fn exp(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    unary(call, f64::exp)
}

pub(crate) fn ln(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    unary(call, f64::ln)
}

pub(crate) fn log10(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    unary(call, f64::log10)
}

pub(crate) fn pi(_call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    Ok(Value::number(std::f64::consts::PI))
}
