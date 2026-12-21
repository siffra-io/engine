//! Compounding, rate and fractional-dollar conversions.
use super::finance_args::map;
use crate::{Call, EngineError, ErrorKind, Value};

pub(crate) fn finance_rate(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let name = call.name().to_owned();
    match name.as_str() {
        "EFFECT" | "NOMINAL" => map(call, [0.0; 2], |[rate, periods]| {
            let periods = periods.trunc();
            if rate <= 0.0 || periods < 1.0 {
                return Err(ErrorKind::Num);
            }
            Ok(if name == "EFFECT" {
                (periods * (rate / periods).ln_1p()).exp_m1()
            } else {
                (rate.ln_1p() / periods).exp_m1() * periods
            })
        }),
        "PDURATION" => map(call, [0.0; 3], |[rate, present, future]| {
            if rate <= 0.0 || present <= 0.0 || future <= 0.0 {
                return Err(ErrorKind::Num);
            }
            Ok(log_ratio(future, present) / rate.ln_1p())
        }),
        "RRI" => map(call, [0.0; 3], |[periods, present, future]| {
            if periods <= 0.0
                || present == 0.0
                || (future != 0.0 && future.is_sign_positive() != present.is_sign_positive())
            {
                return Err(ErrorKind::Num);
            }
            Ok((log_ratio(future.abs(), present.abs()) / periods).exp_m1())
        }),
        "ISPMT" => map(call, [0.0; 4], |[rate, period, periods, present]| {
            if periods == 0.0 {
                return Err(ErrorKind::Div0);
            }
            Ok(present * rate * (period / periods - 1.0))
        }),
        "DOLLARDE" | "DOLLARFR" => map(call, [0.0; 2], |[dollar, fraction]| {
            if fraction < 0.0 {
                return Err(ErrorKind::Num);
            }
            let denominator = fraction.trunc();
            if denominator == 0.0 {
                return Err(ErrorKind::Div0);
            }
            let digits = denominator.log10().ceil();
            let ratio = if digits < 309.0 {
                10.0_f64.powf(digits) / denominator
            } else {
                10.0 * (1e308 / denominator)
            };
            let integer = dollar.trunc();
            let fractional = dollar - integer;
            Ok(integer
                + if name == "DOLLARDE" {
                    fractional * ratio
                } else {
                    fractional / ratio
                })
        }),
        _ => unreachable!(),
    }
}

pub(super) fn log_ratio(numerator: f64, denominator: f64) -> f64 {
    let ratio = numerator / denominator;
    if ratio.is_finite() && ratio > 0.0 {
        if (0.5..=1.5).contains(&ratio) {
            ((numerator - denominator) / denominator).ln_1p()
        } else {
            ratio.ln()
        }
    } else {
        numerator.ln() - denominator.ln()
    }
}
