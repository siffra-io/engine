//! R206: inclusive business-day counts, scalar weekends and whole holidays.
use super::date_args::{date, date_arg, fail, first, map, result};
use super::numeric::number;
use super::reshape_data::read;
use super::text_common::number_arg;
use crate::calendar::{MAX_DAY, MIN_DAY, weekday_monday};
use crate::{Call, EngineError, ErrorKind, Literal, Value};
use std::collections::BTreeSet;

fn weekend(call: &mut Call<'_, '_>, intl: bool) -> Result<Result<[bool; 7], Value>, EngineError> {
    if !intl || call.len() <= 2 || call.is_omitted(2) {
        return Ok(Ok([false, false, false, false, false, true, true]));
    }
    let value = call.value(2)?;
    let mut mask = [false; 7];
    if let Value::Literal(Literal::Text(text)) = &value {
        if text.len() != 7 || !text.bytes().all(|b| b == b'0' || b == b'1') {
            return Ok(Err(fail(call, 2, ErrorKind::Value, "invalid_weekend_mask")));
        }
        for (index, byte) in text.bytes().enumerate() {
            mask[index] = byte == b'1';
        }
    } else {
        let n = match number(call, &value, 2) {
            Ok(n) => n.trunc(),
            Err(error) => return Ok(Err(error)),
        };
        match n {
            1.0..=7.0 => {
                let last = (n as usize + 5) % 7;
                mask[last] = true;
                mask[(last + 6) % 7] = true;
            }
            11.0..=17.0 => mask[(n as usize + 2) % 7] = true,
            _ => return Ok(Err(fail(call, 2, ErrorKind::Num, "invalid_weekend_code"))),
        }
    }
    Ok(Ok(mask))
}

fn holidays(call: &mut Call<'_, '_>, index: usize) -> Result<Result<BTreeSet<i64>, Value>, EngineError> {
    let mut holidays = BTreeSet::new();
    if call.len() <= index || call.is_omitted(index) {
        return Ok(Ok(holidays));
    }
    let data = match read(call, index)? {
        Ok(data) => data,
        Err(error) => return Ok(Err(error)),
    };
    for row in 0..data.rows() {
        for column in 0..data.columns() {
            let value = data.get(row, column)?;
            if matches!(value, Value::Empty) {
                continue;
            }
            match date(call, &value, index) {
                Ok(day) => {
                    holidays.insert(day);
                }
                Err(error) => return Ok(Err(error)),
            }
        }
    }
    Ok(Ok(holidays))
}

/// The holidays that fall on a workday under `mask`, sorted and once each:
/// only those take a day off a count.
fn workday_holidays(mask: &[bool; 7], holidays: &BTreeSet<i64>) -> Vec<i64> {
    holidays
        .iter()
        .copied()
        .filter(|&holiday| !mask[weekday_monday(holiday) as usize])
        .collect()
}

/// Count start..=end (ordered), deducting each workday holiday at most once.
/// `holidays` comes from `workday_holidays`; two binary searches find the
/// ones inside, so a long list costs O(log H) per count.
fn count(start: i64, end: i64, mask: &[bool; 7], holidays: &[i64]) -> i64 {
    if start > end {
        return 0;
    }
    let length = end - start + 1;
    let per_week = mask.iter().filter(|&&weekend| !weekend).count() as i64;
    let mut result = length / 7 * per_week;
    for offset in 0..length % 7 {
        if !mask[weekday_monday(start + offset) as usize] {
            result += 1;
        }
    }
    let inside = holidays.partition_point(|&day| day <= end) - holidays.partition_point(|&day| day < start);
    result - inside as i64
}

fn workday(start: i64, days: f64, mask: &[bool; 7], holidays: &[i64]) -> Option<i64> {
    let amount = days.trunc().abs();
    if amount == 0.0 {
        return Some(start);
    }
    let forward = days >= 0.0;
    let limit = if forward { MAX_DAY - start } else { start - MIN_DAY };
    let elapsed = |distance: i64| {
        if forward {
            count(start + 1, start + distance, mask, holidays)
        } else {
            count(start - distance, start - 1, mask, holidays)
        }
    };
    if (elapsed(limit) as f64) < amount {
        return None;
    }
    let (mut lower, mut upper) = (1, limit);
    while lower < upper {
        let middle = lower + (upper - lower) / 2;
        if elapsed(middle) as f64 >= amount {
            upper = middle;
        } else {
            lower = middle + 1;
        }
    }
    Some(if forward { start + lower } else { start - lower })
}

pub(crate) fn business_date(call: &mut Call<'_, '_>) -> Result<Value, EngineError> {
    let input = match first(call)? {
        Ok(input) => input,
        Err(error) => return Ok(error),
    };
    let network = call.name().starts_with("NETWORKDAYS");
    let end = if network {
        match date_arg(call, 1)? {
            Ok(n) => n as f64,
            Err(error) => return Ok(error),
        }
    } else {
        match number_arg(call, 1, 0.0)? {
            Ok(n) => n,
            Err(error) => return Ok(error),
        }
    };
    let intl = call.name().ends_with(".INTL");
    let mask = match weekend(call, intl)? {
        Ok(mask) => mask,
        Err(error) => return Ok(error),
    };
    if !network && mask.iter().all(|&day| day) {
        return Ok(fail(call, 2, ErrorKind::Value, "weekend_has_no_workdays"));
    }
    let holidays = match holidays(call, if intl { 3 } else { 2 })? {
        Ok(data) => workday_holidays(&mask, &data),
        Err(error) => return Ok(error),
    };
    map(call, &input, |start| {
        if network {
            let end = end as i64;
            let sign = if start <= end { 1 } else { -1 };
            Value::number((sign * count(start.min(end), start.max(end), &mask, &holidays)) as f64)
        } else {
            result(call, workday(start, end, &mask, &holidays), 1)
        }
    })
}
