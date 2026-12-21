//! Numeric cash flow sequences and periodic financial functions.
use super::annuity::growth;
use super::finance_args::{first, map_first, settings};
use super::numeric::finish;
use super::rate_solver::{RateSample, solve_rate};
use super::statistics::visit_numbers;
use crate::{Call, EngineError, ErrorKind, Value};

pub(super) fn flows(
    call: &mut Call<'_, '_>,
    indices: std::ops::Range<usize>,
) -> Result<Result<Vec<f64>, Value>, EngineError> {
    let mut values = Vec::new();
    for index in indices {
        if let Some(error) = visit_numbers(call, index, &mut |run| values.extend_from_slice(run))? {
            return Ok(Err(error));
        }
    }
    Ok(Ok(values))
}

pub(crate) fn npv(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let rate = match first(call)? {
        Ok(rate) => rate,
        Err(error) => return Ok(error),
    };
    let count = call.len();
    let values = match flows(call, 1..count)? {
        Ok(values) => values,
        Err(error) => return Ok(error),
    };
    map_first(call, &rate, |rate| {
        if rate == -1.0 && !values.is_empty() {
            return Err(ErrorKind::Div0);
        }
        Ok(values
            .iter()
            .enumerate()
            .map(|(i, &value)| value * growth(rate, -((i + 1) as f64)))
            .sum())
    })
}

pub(crate) fn fvschedule(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let principal = match first(call)? {
        Ok(value) => value,
        Err(error) => return Ok(error),
    };
    let mut factor = 1.0;
    if let Some(error) = visit_numbers(call, 1, &mut |run| {
        for &rate in run {
            factor *= 1.0 + rate;
        }
    })? {
        return Ok(error);
    }
    map_first(call, &principal, |amount| Ok(amount * factor))
}

pub(crate) fn irr(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let values = match flows(call, 0..1)? {
        Ok(values) => values,
        Err(error) => return Ok(error),
    };
    let mut guess = [0.1];
    if let Some(error) = settings(call, 1, &mut guess)? {
        return Ok(error);
    }
    let dated: Vec<_> = values
        .into_iter()
        .enumerate()
        .map(|(i, value)| (i as f64, value))
        .collect();
    Ok(rate_result(call, flow_rate(&dated, guess[0])))
}

pub(crate) fn mirr(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let values = match flows(call, 0..1)? {
        Ok(values) => values,
        Err(error) => return Ok(error),
    };
    let mut rates = [0.0; 2];
    if let Some(error) = settings(call, 1, &mut rates)? {
        return Ok(error);
    }
    let [finance, reinvest] = rates;
    if values.len() < 2 || !values.iter().any(|&value| value < 0.0) {
        return Ok(call.fail(ErrorKind::Div0, "missing_financed_cash_flow").into());
    }
    let last = (values.len() - 1) as f64;
    let (mut cost, mut proceeds) = (0.0, 0.0);
    for (index, value) in values.into_iter().enumerate() {
        let period = index as f64;
        if value < 0.0 {
            cost -= value * growth(finance, -period);
        } else if value > 0.0 {
            proceeds += value * growth(reinvest, last - period);
        }
    }
    if cost == 0.0 {
        return Ok(call.fail(ErrorKind::Div0, "zero_financed_cash_flow").into());
    }
    let ratio = proceeds / cost;
    Ok(finish(call, (ratio.ln() / last).exp_m1()))
}

pub(super) fn rate_result(call: &Call<'_, '_>, rate: Result<f64, ErrorKind>) -> Value {
    match rate {
        Ok(rate) => finish(call, rate),
        Err(kind) => call.fail(kind, "no_financial_rate").into(),
    }
}

pub(super) fn flow_rate(flows: &[(f64, f64)], guess: f64) -> Result<f64, ErrorKind> {
    if guess <= -1.0 {
        return Err(ErrorKind::Value);
    }
    if !flows.iter().any(|&(_, v)| v < 0.0) || !flows.iter().any(|&(_, v)| v > 0.0) {
        return Err(ErrorKind::Num);
    }
    let (mut earliest, mut latest, mut scale) = (f64::INFINITY, f64::NEG_INFINITY, 0.0_f64);
    for &(time, amount) in flows {
        if amount != 0.0 {
            earliest = earliest.min(time);
            latest = latest.max(time);
            scale = scale.max(amount.abs());
        }
    }
    if earliest == latest {
        let total = flows.iter().map(|&(_, amount)| amount).sum::<f64>();
        return if total == 0.0 { Ok(0.0) } else { Err(ErrorKind::Num) };
    }
    solve_rate(guess, |x| {
        // Rescale around the dominant end of the timeline to avoid overflow.
        let base = if x >= 0.0 { earliest } else { latest };
        let (mut value, mut derivative, mut magnitude) = (0.0, 0.0, 0.0);
        for &(time, amount) in flows {
            if amount != 0.0 {
                let delta = base - time;
                let term = (amount / scale) * (delta * x).exp();
                value += term;
                derivative += delta * term;
                magnitude += term.abs();
            }
        }
        if magnitude < f64::MIN_POSITIVE {
            return log_sample(
                flows
                    .iter()
                    .map(|&(time, amount)| (time, amount.abs().ln(), amount.signum())),
                base,
                x,
            );
        }
        RateSample {
            value,
            derivative,
            magnitude,
        }
    })
    .ok_or(ErrorKind::Num)
}

/// Same R179 solver for derived cash amounts whose logarithms fit even when
/// the amounts themselves exceed Number. Each entry is (time, log(abs), sign).
pub(super) fn log_flow_rate(flows: &[(f64, f64, f64)], guess: f64) -> Result<f64, ErrorKind> {
    if guess <= -1.0 {
        return Err(ErrorKind::Value);
    }
    if flows.iter().any(|entry| entry.1.is_nan() || entry.1 == f64::INFINITY) {
        return Err(ErrorKind::Num);
    }
    let nonzero = |entry: &&(f64, f64, f64)| entry.1 != f64::NEG_INFINITY;
    if !flows.iter().filter(nonzero).any(|entry| entry.2 > 0.0)
        || !flows.iter().filter(nonzero).any(|entry| entry.2 < 0.0)
    {
        return Err(ErrorKind::Num);
    }
    let earliest = flows
        .iter()
        .filter(nonzero)
        .map(|entry| entry.0)
        .fold(f64::INFINITY, f64::min);
    let latest = flows
        .iter()
        .filter(nonzero)
        .map(|entry| entry.0)
        .fold(f64::NEG_INFINITY, f64::max);
    if earliest == latest {
        return if log_sample(flows.iter().copied(), earliest, 0.0).value == 0.0 {
            Ok(0.0)
        } else {
            Err(ErrorKind::Num)
        };
    }
    solve_rate(guess, |x| {
        log_sample(flows.iter().copied(), if x >= 0.0 { earliest } else { latest }, x)
    })
    .ok_or(ErrorKind::Num)
}

fn log_sample(flows: impl Iterator<Item = (f64, f64, f64)> + Clone, base: f64, x: f64) -> RateSample {
    // Shared by ordinary finite cash and log-derived coupons. Scale by the
    // largest discounted term, never a currency unit that can erase small cash.
    let exponent = |time: f64, log_amount: f64| log_amount + (base - time) * x;
    let largest = flows
        .clone()
        .map(|(time, log_amount, _)| exponent(time, log_amount))
        .fold(f64::NEG_INFINITY, f64::max);
    let (mut value, mut derivative, mut magnitude) = (0.0, 0.0, 0.0);
    for (time, log_amount, sign) in flows {
        if log_amount != f64::NEG_INFINITY {
            let term = (exponent(time, log_amount) - largest).exp().copysign(sign);
            value += term;
            derivative += (base - time) * term;
            magnitude += term.abs();
        }
    }
    RateSample {
        value,
        derivative,
        magnitude,
    }
}
