//! R174: typed one-level trigonometry, using Grid's native f64 arithmetic.
use super::numeric::{finish, number, with_settings};
use super::transform::transform;
use crate::{Call, EngineError, ErrorKind, Value};

pub(crate) fn trigonometry(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let input = call.value(0)?;
    transform(call, &input, |value| {
        let n = match number(call, value, 0) {
            Ok(n) => n,
            Err(error) => return error,
        };
        match apply(call.name(), n) {
            Ok(result) => finish(call, result),
            Err(kind) => call
                .fail(kind, "numeric_domain_or_pole")
                .argument(1)
                .with(value.clone())
                .into(),
        }
    })
}

fn apply(name: &str, n: f64) -> Result<f64, ErrorKind> {
    let reciprocal = |n: f64| if n == 0.0 { Err(ErrorKind::Div0) } else { Ok(1.0 / n) };
    Ok(match name {
        "SIN" => n.sin(),
        "COS" => n.cos(),
        "TAN" => n.tan(),
        "ASIN" => n.asin(),
        "ACOS" => n.acos(),
        "ATAN" => n.atan(),
        "SINH" => n.sinh(),
        "COSH" => n.cosh(),
        "TANH" => n.tanh(),
        "ASINH" => n.asinh(),
        "ACOSH" => n.acosh(),
        "ATANH" => n.atanh(),
        "ACOT" => 1.0_f64.atan2(n),
        "ACOTH" if n.abs() > 1.0 => (0.5 * (2.0 / (n.abs() - 1.0)).ln_1p()).copysign(n),
        "ACOTH" => return Err(ErrorKind::Num),
        "COT" => return reciprocal(n.tan()),
        "CSC" => return reciprocal(n.sin()),
        "SEC" => return reciprocal(n.cos()),
        "COTH" => return reciprocal(n.tanh()),
        "CSCH" if n == 0.0 => return Err(ErrorKind::Div0),
        // Avoid overflowing cosh/sinh before taking their reciprocal.
        "CSCH" => {
            let a = n.abs();
            let top = (std::f64::consts::LN_2 - a).exp();
            let bottom = if a > 350.0 { 1.0 } else { -(-2.0 * a).exp_m1() };
            (top / bottom).copysign(n)
        }
        "SECH" => {
            let e = (-n.abs()).exp();
            (std::f64::consts::LN_2 - n.abs()).exp() / (1.0 + e * e)
        }
        "DEGREES" => n.to_degrees(),
        "RADIANS" => n.to_radians(),
        "SQRTPI" => n.sqrt() * std::f64::consts::PI.sqrt(),
        _ => return Err(ErrorKind::Value),
    })
}

pub(crate) fn atan2(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    with_settings(call, &[0.0, 0.0], |n| {
        if n[0] == 0.0 && n[1] == 0.0 {
            Err(ErrorKind::Div0)
        } else {
            Ok(n[1].atan2(n[0]))
        }
    })
}
