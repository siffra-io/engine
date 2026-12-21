//! R206: typed date/time components and documented week numbering modes.
use super::date_args::{date, fail, time};
use super::date_construct::iso_week;
use super::text_common::number_arg;
use super::transform::transform;
use crate::calendar::{civil, day, weekday_monday};
use crate::{Call, EngineError, ErrorKind, Value};

pub(crate) fn extract_date_time(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let input = call.value(0)?;
    let clock = matches!(call.name(), "HOUR" | "MINUTE" | "SECOND");
    let parse = |value: &Value| {
        if clock {
            time(call, value).map(|_| ())
        } else {
            date(call, value, 0).map(|_| ())
        }
    };
    if !matches!(input, Value::List(_) | Value::Array(_))
        && let Err(error) = parse(&input)
    {
        return Ok(error);
    }
    let mode = if matches!(call.name(), "WEEKDAY" | "WEEKNUM") {
        match number_arg(call, 1, 1.0)? {
            Ok(n) => n.trunc(),
            Err(error) => return Ok(error),
        }
    } else {
        1.0
    };
    let name = call.name();
    transform(call, &input, |value| {
        if clock {
            return match time(call, value) {
                Err(error) => error,
                Ok(ms) => Value::number(match name {
                    "HOUR" => (ms / 3_600_000.0).floor(),
                    "MINUTE" => (ms / 60_000.0).floor() % 60.0,
                    _ => (ms / 1000.0).floor() % 60.0,
                }),
            };
        }
        let date = match date(call, value, 0) {
            Ok(n) => n,
            Err(error) => return error,
        };
        let (year, month, dom) = civil(date);
        let monday = weekday_monday(date);
        let number = match name {
            "YEAR" => year,
            "MONTH" => i64::from(month),
            "DAY" => i64::from(dom),
            "ISOWEEKNUM" => iso_week(date),
            "WEEKNUM" if mode == 21.0 => iso_week(date),
            _ => {
                let first = match mode {
                    1.0 => 6,
                    2.0 | 3.0 => 0,
                    11.0..=17.0 => mode as u32 - 11,
                    _ => return fail(call, 1, ErrorKind::Num, "invalid_week_mode"),
                };
                if name == "WEEKDAY" {
                    i64::from((monday + 7 - first) % 7) + i64::from(mode != 3.0)
                } else {
                    if mode == 3.0 {
                        return fail(call, 1, ErrorKind::Num, "invalid_week_mode");
                    }
                    let january = day(year, 1, 1);
                    (date - january + i64::from((weekday_monday(january) + 7 - first) % 7)) / 7 + 1
                }
            }
        };
        Value::number(number as f64)
    })
}
