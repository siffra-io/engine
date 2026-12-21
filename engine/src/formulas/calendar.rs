//! R88/R206: Gregorian calendar arithmetic in whole days since 1970-01-01.
//! Shared with securities; no Excel serial calendar or time zone is involved.
pub(crate) const MIN_DAY: i64 = -719_162;
pub(crate) const MAX_DAY: i64 = 2_932_896;
pub(crate) const DAY_MS: f64 = 86_400_000.0;

pub(crate) fn leap(year: i64) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

pub(crate) fn days_in_month(year: i64, month: u32) -> u32 {
    match month {
        2 => {
            if leap(year) {
                29
            } else {
                28
            }
        }
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// Gregorian civil-to-days algorithm, valid also for adjacent boundary years.
/// https://howardhinnant.github.io/date_algorithms.html#days_from_civil
pub(crate) fn day(year: i64, month: u32, day: u32) -> i64 {
    wide_day(i128::from(year), month, day) as i64
}

fn wide_day(year: i128, month: u32, day: u32) -> i128 {
    let year = year - i128::from(month <= 2);
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let month = i128::from(month) + if month > 2 { -3 } else { 9 };
    let day_of_year = (153 * month + 2) / 5 + i128::from(day) - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// DATE rollover with a wide intermediate before validating the final day.
pub(crate) fn rolled_day(year: i64, month: i64, date: i64) -> Option<i64> {
    let index = i128::from(year) * 12 + i128::from(month) - 1;
    let year = index.div_euclid(12);
    let month = index.rem_euclid(12) as u32 + 1;
    i64::try_from(wide_day(year, month, 1) + i128::from(date) - 1).ok()
}

/// Gregorian inverse, for validated dates or their adjacent week-year days.
pub(crate) fn civil(day: i64) -> (i64, u32, u32) {
    let shifted = day + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted - era * 146_097;
    let year = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year + year / 4 - year / 100);
    let month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month + 2) / 5 + 1;
    let month = month + if month < 10 { 3 } else { -9 };
    (era * 400 + year + i64::from(month <= 2), month as u32, day as u32)
}

/// Monday is zero, Sunday six (1970-01-01 is Thursday).
pub(crate) fn weekday_monday(day: i64) -> u32 {
    (day + 3).rem_euclid(7) as u32
}

/// Add calendar months, clamping to month end; EOMONTH requests the last day.
pub(crate) fn shift_months(start: i64, months: i64, end_of_month: bool) -> Option<i64> {
    let (year, month, original_day) = civil(start);
    let index = year
        .checked_mul(12)?
        .checked_add(i64::from(month) - 1)?
        .checked_add(months)?;
    let year = index.div_euclid(12);
    if !(1..=9999).contains(&year) {
        return None;
    }
    let month = index.rem_euclid(12) as u32 + 1;
    let last = days_in_month(year, month);
    Some(day(
        year,
        month,
        if end_of_month { last } else { original_day.min(last) },
    ))
}
