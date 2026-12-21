//! R88: pair cash flows with typed Dates before dropping Empty.
use super::cash_flows::{flow_rate, rate_result};
use super::finance_args::{first, map_first, settings};
use super::paired_statistics::numeric;
use super::reshape_data::read;
use crate::{Call, EngineError, ErrorKind, Literal, Value};

type DatedSchedule = Vec<(f64, f64)>;

fn paired_dates(call: &mut Call<'_, '_>, first: usize) -> Result<Result<DatedSchedule, Value>, EngineError> {
    let values = match read(call, first)? {
        Ok(data) => data,
        Err(error) => return Ok(Err(error)),
    };
    let dates = match read(call, first + 1)? {
        Ok(data) => data,
        Err(error) => return Ok(Err(error)),
    };
    let count = values.rows() * values.columns();
    if count != dates.rows() * dates.columns() {
        return Ok(Err(call
            .fail(ErrorKind::NotAvailable, "paired_position_count_mismatch")
            .into()));
    }
    let mut cash = Vec::new();
    let mut start = None;
    for i in 0..count {
        let amount = match numeric(call, values.get(i / values.columns(), i % values.columns())?, first) {
            Ok(amount) => amount,
            Err(error) => return Ok(Err(error)),
        };
        let date = match dates.get(i / dates.columns(), i % dates.columns())? {
            Value::Empty => None,
            Value::Literal(Literal::Date(day)) => Some(day),
            error @ Value::Error(_) => return Ok(Err(error)),
            value => {
                return Ok(Err(call
                    .fail(ErrorKind::Value, "expected_date")
                    .argument(first as u32 + 2)
                    .received(&value)
                    .into()));
            }
        };
        if let (Some(amount), Some(day)) = (amount, date) {
            let time = (day - *start.get_or_insert(day)) / 365.0;
            cash.push((time, amount));
        }
    }
    Ok(Ok(cash))
}

pub(crate) fn xnpv(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let rate = match first(call)? {
        Ok(value) => value,
        Err(error) => return Ok(error),
    };
    let cash = match paired_dates(call, 1)? {
        Ok(cash) => cash,
        Err(error) => return Ok(error),
    };
    map_first(call, &rate, |rate| {
        if rate <= -1.0 || cash.is_empty() || cash.iter().any(|&(time, _)| time < 0.0) {
            return Err(ErrorKind::Num);
        }
        let logarithm = rate.ln_1p();
        Ok(cash
            .iter()
            .map(|&(time, amount)| amount * (-time * logarithm).exp())
            .sum())
    })
}

pub(crate) fn xirr(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let cash = match paired_dates(call, 0)? {
        Ok(cash) => cash,
        Err(error) => return Ok(error),
    };
    let mut guess = [0.1];
    if let Some(error) = settings(call, 2, &mut guess)? {
        return Ok(error);
    }
    Ok(rate_result(call, flow_rate(&cash, guess[0])))
}
