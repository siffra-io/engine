//! R206: complete periods, actual remainders and shared day counts.
use super::date_args::{date_arg, fail, first, map};
use super::text_common::{bool_arg, number_arg, text_arg};
use crate::calendar::{civil, day, shift_months};
use crate::{Call, EngineError, ErrorKind, Value};

fn complete_months(start: i64, end: i64) -> i64 {
    let (y1, m1, d1) = civil(start);
    let (y2, m2, d2) = civil(end);
    (y2 - y1) * 12 + i64::from(m2) - i64::from(m1) - i64::from(d2 < d1)
}

fn datedif(start: i64, end: i64, unit: &str) -> Option<i64> {
    if start > end {
        return None;
    }
    let (y1, m1, d1) = civil(start);
    let (y2, m2, d2) = civil(end);
    let months = complete_months(start, end).max(0);
    Some(match unit {
        "D" => end - start,
        "Y" => y2 - y1 - i64::from((m2, d2) < (m1, d1)),
        "M" => months,
        "YM" => months % 12,
        "MD" => end - shift_months(start, months, false)?,
        // Excel YD projects the end's month/day onto the start year (or
        // its next year). DATE rollover preserves leap-day behavior.
        "YD" => {
            let year = y1 + i64::from((m2, d2) < (m1, d1));
            day(year, m2, 1) + i64::from(d2) - 1 - start
        }
        _ => return None,
    })
}

pub(crate) fn date_difference(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let input = match first(call)? {
        Ok(v) => v,
        Err(error) => return Ok(error),
    };
    let end = match date_arg(call, 1)? {
        Ok(n) => n,
        Err(error) => return Ok(error),
    };
    let name = call.name().to_owned();
    let mut unit = String::new();
    let mut european = false;
    let mut basis = 0;
    match name.as_str() {
        "DATEDIF" => {
            unit = match text_arg(call, 2, "")? {
                Ok(t) => t.to_ascii_uppercase(),
                Err(error) => return Ok(error),
            }
        }
        "DAYS360" => {
            european = match bool_arg(call, 2, false)? {
                Ok(b) => b,
                Err(error) => return Ok(error),
            }
        }
        "YEARFRAC" => {
            let n = match number_arg(call, 2, 0.0)? {
                Ok(n) => n.trunc(),
                Err(error) => return Ok(error),
            };
            if !(0.0..=4.0).contains(&n) {
                return Ok(fail(call, 2, ErrorKind::Num, "invalid_day_count_basis"));
            }
            basis = n as u8;
        }
        _ => {}
    }
    map(call, &input, |start| match name.as_str() {
        "DAYS" => Value::number((start - end) as f64),
        "DAYS360" => Value::number(crate::day_count::days360(start, end, european) as f64),
        "YEARFRAC" => Value::number(crate::day_count::year_fraction(start, end, basis)),
        _ => match datedif(start, end, &unit) {
            Some(n) => Value::number(n as f64),
            None => fail(call, 0, ErrorKind::Num, "invalid_date_interval_or_unit"),
        },
    })
}
