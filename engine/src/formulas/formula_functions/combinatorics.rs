//! R174: integer counting functions; only the first parameter transforms.
use super::numeric::with_settings;
use crate::{Call, EngineError, ErrorKind, Value};

pub(crate) fn factorial(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let double = call.name() == "FACTDOUBLE";
    with_settings(call, &[0.0], |values| {
        let raw = values[0];
        let n = raw.trunc();
        if if double {
            raw < -1.0 || n > 300.0
        } else {
            raw < 0.0 || n > 170.0
        } {
            return Err(ErrorKind::Num);
        }
        let mut result = 1.0;
        let first = if double && (n as usize).is_multiple_of(2) { 2 } else { 1 };
        for factor in (first..=n as usize).step_by(if double { 2 } else { 1 }) {
            result *= factor as f64;
        }
        Ok(result)
    })
}

/// C(base+count,count), without factorial overflow or an unbounded loop.
pub(super) fn choose_count(base: f64, count: f64) -> Result<f64, ErrorKind> {
    let k = base.min(count);
    let base = base.max(count);
    // C(base+k,k) >= 2^k here; larger counts cannot have a finite answer.
    if k >= 1024.0 {
        return Err(ErrorKind::Num);
    }
    let mut result = 1.0;
    for i in 1..=k as usize {
        result *= (base + i as f64) / i as f64;
        if !result.is_finite() {
            return Err(ErrorKind::Num);
        }
    }
    Ok(result.round())
}

pub(crate) fn combinations(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let name = call.name().to_owned();
    with_settings(call, &[0.0, 0.0], |values| {
        let (n, k) = (values[0].trunc(), values[1].trunc());
        let negative = match name.as_str() {
            "COMBINA" => n < 0.0 || values[1] < 0.0,
            "PERMUTATIONA" => values[0] < 0.0 || k < 0.0,
            _ => values[0] < 0.0 || values[1] < 0.0,
        };
        if negative {
            return Err(ErrorKind::Num);
        }
        match name.as_str() {
            "COMBINA" => {
                if k == 0.0 {
                    Ok(1.0)
                } else if n == 0.0 {
                    Err(ErrorKind::Num)
                } else {
                    choose_count(n - 1.0, k)
                }
            }
            "PERMUTATIONA" => Ok(n.powf(k)),
            _ if k > n => Err(ErrorKind::Num),
            "COMBIN" => choose_count(n - k, k),
            _ => {
                if k > 170.0 {
                    return Err(ErrorKind::Num);
                }
                let mut result = 1.0;
                for i in 0..k as usize {
                    result *= n - i as f64;
                }
                Ok(result)
            }
        }
    })
}
