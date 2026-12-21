//! R206: day-count conventions shared by the date and bond functions.
use crate::calendar::{civil, day, days_in_month, leap};

fn thirty(start: i64, end: i64, european: bool, yearfrac: bool) -> i64 {
    if start == end {
        return 0;
    }
    let (y1, m1, d1) = civil(start);
    let (y2, m2, d2) = civil(end);
    let (mut a, mut b) = (i64::from(d1), i64::from(d2));
    if european {
        a = a.min(30);
        b = b.min(30);
    } else if yearfrac {
        // Excel YEARFRAC basis 0 differs from DAYS360 at February ends.
        // OASIS Office Formula TC, Excel's YEARFRAC algorithm, 2008-06-13.
        if a == 31 {
            a = 30;
            if b == 31 {
                b = 30;
            }
        } else if a == 30 && b == 31 {
            b = 30;
        } else if m1 == 2 && d1 == days_in_month(y1, m1) {
            a = 30;
            if m2 == 2 && d2 == days_in_month(y2, m2) {
                b = 30;
            }
        }
    } else {
        // NASD: the start's last day becomes 30. End 31 becomes 30 only
        // when the adjusted start is 30; otherwise it rolls to next month.
        if d1 == days_in_month(y1, m1) {
            a = 30;
        }
        if b == 31 && a >= 30 {
            b = 30;
        }
    }
    360 * (y2 - y1) + 30 * (i64::from(m2) - i64::from(m1)) + b - a
}

/// Signed DAYS360, with the selected US NASD or European convention.
pub(crate) fn days360(start: i64, end: i64, european: bool) -> i64 {
    thirty(start, end, european, false)
}

/// Signed conventional days: bases 0/4 use 30/360, others actual days.
/// Caller validates basis 0..=4. US 30/360 uses YEARFRAC/bond February rules.
pub(crate) fn day_count(start: i64, end: i64, basis: u8) -> i64 {
    if start > end {
        return -day_count(end, start, basis);
    }
    match basis {
        0 => thirty(start, end, false, true),
        4 => thirty(start, end, true, true),
        _ => end - start,
    }
}

/// Nonnegative Excel YEARFRAC; caller validates basis 0..=4.
/// Actual/actual uses 365/366 for up to one apparent calendar year, otherwise
/// the average length of every touched calendar year, including both ends.
pub(crate) fn year_fraction(start: i64, end: i64, basis: u8) -> f64 {
    let (start, end) = (start.min(end), start.max(end));
    let denominator = match basis {
        0 | 2 | 4 => 360.0,
        3 => 365.0,
        _ => {
            let (y1, m1, d1) = civil(start);
            let (y2, m2, d2) = civil(end);
            if y1 == y2 || (y2 == y1 + 1 && (m1, d1) >= (m2, d2)) {
                let includes_leap = (y1 == y2 && leap(y1))
                    || [y1, y2]
                        .iter()
                        .any(|&year| leap(year) && start <= day(year, 2, 29) && day(year, 2, 29) <= end);
                if includes_leap { 366.0 } else { 365.0 }
            } else {
                (day(y2 + 1, 1, 1) - day(y1, 1, 1)) as f64 / (y2 - y1 + 1) as f64
            }
        }
    };
    day_count(start, end, basis) as f64 / denominator
}
