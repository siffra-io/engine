//! R206: constructors use Numbers; dates use literal Gregorian years.
use super::date_args::{fail, result};
use super::numeric::number;
use super::text_common::number_arg;
use super::transform::transform;
use crate::calendar::{DAY_MS, day, rolled_day};
use crate::{Call, EngineError, ErrorKind, Literal, Value};

fn rolled_date(year: f64, month: f64, date: f64) -> Option<i64> {
    let year = year.trunc();
    if !(1.0..=9999.0).contains(&year) {
        return None;
    }
    // Use a wider intermediate so even opposing large month/day offsets
    // cannot overflow before the final calendar range is checked.
    let month = month.trunc();
    let date = date.trunc();
    if month.abs() >= i64::MAX as f64 || date.abs() >= i64::MAX as f64 {
        return None;
    }
    rolled_day(year as i64, month as i64, date as i64)
}

pub(crate) fn construct_date_time(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let input = call.value(0)?;
    if !matches!(input, Value::List(_) | Value::Array(_))
        && let Err(error) = number(call, &input, 0)
    {
        return Ok(error);
    }
    let second = match number_arg(call, 1, 0.0)? {
        Ok(n) => n,
        Err(error) => return Ok(error),
    };
    let third = match number_arg(call, 2, 0.0)? {
        Ok(n) => n,
        Err(error) => return Ok(error),
    };
    transform(call, &input, |value| {
        let first = match number(call, value, 0) {
            Ok(n) => n,
            Err(error) => return error,
        };
        if call.name() == "DATE" {
            return result(call, rolled_date(first, second, third), 0);
        }
        let parts = [first.trunc(), second.trunc(), third.trunc()];
        let seconds = parts[0] * 3600.0 + parts[1] * 60.0 + parts[2];
        if parts.iter().any(|n| !(-32768.0..=32767.0).contains(n)) || seconds < 0.0 {
            return fail(call, 0, ErrorKind::Num, "invalid_time_components");
        }
        let ms = seconds * 1000.0;
        Value::Literal(Literal::Time(ms.rem_euclid(DAY_MS)))
    })
}

pub(crate) fn shift_date(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let input = match super::date_args::first(call)? {
        Ok(v) => v,
        Err(error) => return Ok(error),
    };
    let months = match number_arg(call, 1, 0.0)? {
        Ok(n) => n.trunc(),
        Err(error) => return Ok(error),
    };
    let end_of_month = call.name() == "EOMONTH";
    super::date_args::map(call, &input, |start| {
        result(
            call,
            if months.abs() >= i64::MAX as f64 {
                None
            } else {
                crate::calendar::shift_months(start, months as i64, end_of_month)
            },
            1,
        )
    })
}

pub(super) fn iso_week(date: i64) -> i64 {
    let thursday = date + 3 - i64::from(crate::calendar::weekday_monday(date));
    let (year, _, _) = crate::calendar::civil(thursday);
    (thursday - day(year, 1, 1)) / 7 + 1
}
