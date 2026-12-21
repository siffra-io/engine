//! R88: locale-free ISO serialization, for the text functions.
use crate::Literal;

fn date(days: i64) -> String {
    // Gregorian civil-from-days algorithm: https://howardhinnant.github.io/date_algorithms.html#civil_from_days
    let shifted = i128::from(days) + 719_468;
    let era = shifted.div_euclid(146_097);
    let day = shifted - era * 146_097;
    let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let day_of_year = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month + 2) / 5 + 1;
    let month = month + if month < 10 { 3 } else { -9 };
    let year = era * 400 + year + i128::from(month <= 2);
    let year = if (0..=9999).contains(&year) {
        format!("{year:04}")
    } else {
        format!("{}{year:06}", if year < 0 { "-" } else { "+" }, year = year.abs())
    };
    format!("{year}-{month:02}-{day:02}")
}
fn clock(ms: f64) -> Option<String> {
    if !ms.is_finite() || !(0.0..86_400_000.0).contains(&ms) {
        return None;
    }
    let whole = ms.floor() as u32;
    let fraction = ms.fract().to_string();
    let fraction = fraction.strip_prefix("0.").unwrap_or("");
    Some(format!(
        "{:02}:{:02}:{:02}.{:03}{}",
        whole / 3_600_000,
        whole / 60_000 % 60,
        whole / 1000 % 60,
        whole % 1000,
        fraction
    ))
}
fn seconds(ms: f64) -> String {
    // Shift the shortest decimal milliseconds without a floating division or underflow.
    let text = ms.abs().to_string();
    let (whole, fraction) = text.split_once('.').unwrap_or((&text, ""));
    let digits = format!("{whole}{fraction}");
    let point = whole.len() as isize - 3;
    let mut result = if point > 0 {
        format!("{}.{}", &digits[..point as usize], &digits[point as usize..])
    } else {
        format!("0.{}{}", "0".repeat((-point) as usize), digits)
    };
    while result.ends_with('0') {
        result.pop();
    }
    if result.ends_with('.') {
        result.pop();
    }
    result
}
pub(super) fn iso(value: &Literal) -> Option<String> {
    match value {
        Literal::Date(day)
            if day.is_finite() && day.fract() == 0.0 && *day >= i64::MIN as f64 && *day < i64::MAX as f64 =>
        {
            Some(date(*day as i64))
        }
        Literal::Time(ms) => clock(*ms),
        Literal::DateTime(ms) if ms.is_finite() => {
            let mut days = (*ms / 86_400_000.0).floor();
            let mut time = *ms - days * 86_400_000.0;
            if time >= 86_400_000.0 {
                days += 1.0;
                time = 0.0;
            }
            if days < i64::MIN as f64 || days >= i64::MAX as f64 {
                return None;
            }
            Some(format!("{}T{}", date(days as i64), clock(time)?))
        }
        Literal::Duration(ms) if ms.is_finite() => {
            Some(format!("{}PT{}S", if *ms < 0.0 { "-" } else { "" }, seconds(*ms)))
        }
        _ => None,
    }
}
