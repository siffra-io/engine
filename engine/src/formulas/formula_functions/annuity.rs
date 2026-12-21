//! Payments, balances and periods with a shared annuity factor.
use super::finance_args::{due, map};
use crate::{Call, EngineError, ErrorKind, Value};

pub(super) fn growth(rate: f64, periods: f64) -> f64 {
    if rate > -1.0 {
        (periods * rate.ln_1p()).exp()
    } else {
        (1.0 + rate).powf(periods)
    }
}

pub(super) fn annuity(rate: f64, periods: f64) -> f64 {
    if rate == 0.0 {
        periods
    } else if rate > -1.0 {
        (periods * rate.ln_1p()).exp_m1() / rate
    } else {
        (growth(rate, periods) - 1.0) / rate
    }
}

pub(super) fn payment(rate: f64, periods: f64, present: f64, future: f64, due: bool) -> Result<f64, ErrorKind> {
    if rate <= -1.0 || periods == 0.0 {
        return Err(ErrorKind::Num);
    }
    let timing = if due { 1.0 + rate } else { 1.0 };
    if periods * rate > 0.0 {
        Ok(-(present + future * growth(rate, -periods)) / (-annuity(rate, -periods) * timing))
    } else {
        Ok(-(present * growth(rate, periods) + future) / (annuity(rate, periods) * timing))
    }
}

fn balance(rate: f64, periods: f64, pmt: f64, present: f64, due: bool) -> f64 {
    let timing = if due { 1.0 + rate } else { 1.0 };
    -(present * growth(rate, periods) + pmt * timing * annuity(rate, periods))
}

pub(crate) fn annuity_function(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let name = call.name().to_owned();
    map(call, [0.0; 5], |[rate, periods, amount, other, timing]| {
        let due = due(timing)?;
        let timing = if due { 1.0 + rate } else { 1.0 };
        match name.as_str() {
            "PMT" => payment(rate, periods, amount, other, due),
            "FV" => Ok(balance(rate, periods, amount, other, due)),
            "PV" => {
                if rate == -1.0 && periods > 0.0 {
                    return Err(ErrorKind::Div0);
                }
                Ok(-other * growth(rate, -periods) + amount * timing * annuity(rate, -periods))
            }
            "NPER" => {
                // For NPER the second argument is the payment and the third is the present value.
                if rate <= -1.0 {
                    return Err(ErrorKind::Num);
                }
                if rate == 0.0 {
                    return if periods == 0.0 {
                        Err(ErrorKind::Div0)
                    } else {
                        Ok(-(amount + other) / periods)
                    };
                }
                let paid = periods * timing;
                let denominator = amount.mul_add(rate, paid);
                let change = -(amount + other) * rate / denominator;
                let ratio = (-other).mul_add(rate, paid) / denominator;
                Ok(if change.abs() < 0.5 { change.ln_1p() } else { ratio.ln() } / rate.ln_1p())
            }
            _ => unreachable!(),
        }
    })
}

fn interest(rate: f64, period: f64, pmt: f64, present: f64, due: bool) -> f64 {
    if rate == 0.0 || (due && period == 1.0) {
        return 0.0;
    }
    let accrued = rate * balance(rate, period - 1.0, pmt, present, due);
    if due { accrued / (1.0 + rate) } else { accrued }
}

pub(crate) fn payment_part(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let principal = call.name() == "PPMT";
    map(call, [0.0; 6], |[rate, period, periods, present, future, timing]| {
        let due = due(timing)?;
        if period < 1.0 || period > periods {
            return Err(ErrorKind::Num);
        }
        let pmt = payment(rate, periods, present, future, due)?;
        let interest = interest(rate, period, pmt, present, due);
        Ok(if principal { pmt - interest } else { interest })
    })
}

pub(crate) fn cumulative_payment(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let principal = call.name() == "CUMPRINC";
    map(call, [0.0; 6], |[rate, periods, present, start, end, timing]| {
        let due = due(timing).map_err(|_| ErrorKind::Num)?;
        if rate <= 0.0 || periods <= 0.0 || present <= 0.0 || start < 1.0 || end < start || end > periods {
            return Err(ErrorKind::Num);
        }
        let (start, end) = (start.ceil(), end.floor());
        if end < start {
            return Ok(0.0);
        }
        let count = end - start + 1.0;
        let pmt = payment(rate, periods, present, 0.0, due)?;
        let due_first = due && start == 1.0;
        let regular_count = if due_first { count - 1.0 } else { count };
        // Sum backwards from the last payment using discounted terms. The
        // principal at the start can underflow even when the total is finite.
        let regular = pmt * growth(rate, end - periods) * -annuity(rate, -regular_count);
        let total_principal = if due_first { pmt + regular } else { regular };
        Ok(if principal {
            total_principal
        } else {
            pmt * count - total_principal
        })
    })
}
