//! Straight-line and declining-balance depreciation.
use super::finance_args::map;
use crate::{Call, EngineError, ErrorKind, Value};

pub(crate) fn depreciation(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    match call.name() {
        "SLN" => map(call, [0.0; 3], |[cost, salvage, life]| {
            if life == 0.0 {
                Err(ErrorKind::Div0)
            } else {
                Ok((cost - salvage) / life)
            }
        }),
        "SYD" => map(call, [0.0; 4], |[cost, salvage, life, period]| {
            if salvage < 0.0 || period <= 0.0 || period > life {
                return Err(ErrorKind::Num);
            }
            Ok((cost - salvage) / life * (2.0 * ((life - period + 1.0) / (life + 1.0))))
        }),
        "DB" => map(call, [0.0, 0.0, 0.0, 0.0, 12.0], fixed_decline),
        "DDB" => map(call, [0.0, 0.0, 0.0, 0.0, 2.0], double_decline),
        _ => unreachable!(),
    }
}

fn fixed_decline([cost, salvage, life, period, months]: [f64; 5]) -> Result<f64, ErrorKind> {
    let (period, months) = (period.trunc(), months.trunc());
    if cost < 0.0
        || salvage < 0.0
        || life <= 0.0
        || !(1.0..=12.0).contains(&months)
        || period < 1.0
        || period > life + f64::from(months < 12.0)
    {
        return Err(ErrorKind::Num);
    }
    if cost == 0.0 {
        return Ok(0.0);
    }
    let rate = ((1.0 - (salvage / cost).powf(1.0 / life)) * 1000.0).round() / 1000.0;
    let first = cost * rate * (months / 12.0);
    if period == 1.0 {
        return Ok(first);
    }
    let book = (cost - first) * (1.0 - rate).powf(period - 2.0);
    Ok(book * rate * if period > life { (12.0 - months) / 12.0 } else { 1.0 })
}

fn double_decline([cost, salvage, life, period, factor]: [f64; 5]) -> Result<f64, ErrorKind> {
    if cost < 0.0 || salvage < 0.0 || life <= 0.0 || period <= 0.0 || period > life || factor <= 0.0 {
        return Err(ErrorKind::Num);
    }
    let rate = (factor / life).min(1.0);
    let book = declining_book(cost, rate, (period - 1.0).max(0.0));
    Ok(decline(book, salvage, rate))
}

pub(super) fn declining_book(cost: f64, rate: f64, periods: f64) -> f64 {
    if periods == 0.0 {
        cost
    } else {
        cost * (periods * (-rate).ln_1p()).exp()
    }
}

pub(super) fn decline(book: f64, salvage: f64, rate: f64) -> f64 {
    (book - salvage).max(0.0).min(book * rate)
}
