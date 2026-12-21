//! Excel's numbers that mean dates and times, made Grid values (step 2).
//! Excel keeps a date as a serial, days since 1899-12-30, and shows
//! it as a date only through the cell's format; Grid has real Dates, Times,
//! DateTimes and Durations, and a Number where a date is expected is an
//! error.

use crate::wire::Value;

/// Milliseconds in a day.
pub const DAY_MS: f64 = 86_400_000.0;

/// The serial of 1970-01-01.
const EPOCH: f64 = 25_569.0;

/// The serial Excel gives 29 February 1900, a day that never was (Lotus's
/// leap-year mistake). Serials below it are one day off from the calendar.
pub const LEAP_BUG: f64 = 60.0;

/// A serial in a date or time format, as a Grid value: a whole serial is a
/// Date, a fraction under one day a Time, anything else a DateTime.
/// 29 February 1900 stays a Number.
pub fn serial(n: f64) -> Value {
    if n == LEAP_BUG || !n.is_finite() || n < 0.0 {
        return Value::Number(n);
    }
    if n < 1.0 {
        let ms = (n * DAY_MS).round();
        return if ms >= DAY_MS {
            Value::Date(1 - EPOCH as i32)
        } else {
            Value::Time(ms as u32)
        };
    }
    // Before 1 March 1900 Excel counts one day too many.
    let days = if n < LEAP_BUG { n + 1.0 } else { n } - EPOCH;
    let ms = (days * DAY_MS).round();
    if ms % DAY_MS == 0.0 {
        Value::Date((ms / DAY_MS) as i32)
    } else {
        Value::DateTime(ms)
    }
}

/// The number a text spells, if it is plainly one: `12`, `-3.5`, `1,250`,
/// `2E-3`. Text with a leading zero (`007`, an id or a code) stays text.
pub fn number_text(text: &str) -> Option<f64> {
    let t = text.trim();
    let digits = t.trim_start_matches(['-', '+']);
    if digits.len() > 1 && digits.starts_with('0') && !digits.starts_with("0.") {
        return None;
    }
    if !digits.starts_with(|c: char| c.is_ascii_digit() || c == '.') {
        return None;
    }
    // Thousands separators only in groups of three.
    let plain = if t.contains(',') {
        let whole = digits.split(['.', 'e', 'E']).next().unwrap_or_default();
        let groups: Vec<&str> = whole.split(',').collect();
        let fits = groups[0].len() <= 3
            && !groups[0].is_empty()
            && groups[1..].iter().all(|g| g.len() == 3);
        if !fits {
            return None;
        }
        t.replace(',', "")
    } else {
        t.to_string()
    };
    plain.parse::<f64>().ok().filter(|n| n.is_finite())
}

/// Whether a column with this many numbers and texts is a column of
/// numbers: at least three numbers, and four in five of its values.
pub fn number_column(numbers: usize, texts: usize) -> bool {
    numbers >= 3 && numbers * 5 >= (numbers + texts) * 4
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serials_become_dates_and_times() {
        // 2024-01-15 is serial 45306, 19737 days after 1970-01-01.
        assert_eq!(serial(45_306.0), Value::Date(19_737));
        assert_eq!(serial(25_569.0), Value::Date(0));
        assert_eq!(serial(0.5), Value::Time(43_200_000));
        assert_eq!(serial(45_306.25), Value::DateTime(19_737.25 * DAY_MS));
        // 1900-01-01 is serial 1; 1900-02-28 is 59, and 1900-03-01 is 61.
        assert_eq!(serial(1.0), Value::Date(-25_567));
        assert_eq!(serial(59.0), Value::Date(-25_509));
        assert_eq!(serial(61.0), Value::Date(-25_508));
        assert_eq!(serial(60.0), Value::Number(60.0));
    }

    #[test]
    fn numbers_typed_as_text() {
        assert_eq!(number_text(" 12 "), Some(12.0));
        assert_eq!(number_text("-3.5"), Some(-3.5));
        assert_eq!(number_text("1,250.5"), Some(1250.5));
        assert_eq!(number_text("0.25"), Some(0.25));
        assert_eq!(number_text("007"), None);
        assert_eq!(number_text("12,5"), None);
        assert_eq!(number_text("1E3"), Some(1000.0));
        assert_eq!(number_text("inf"), None);
        assert_eq!(number_text("Total"), None);
        assert!(number_column(8, 2));
        assert!(!number_column(2, 0));
        assert!(!number_column(6, 4));
    }
}
