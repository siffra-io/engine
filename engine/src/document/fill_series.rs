//! R204: what a series fill continues. One line of source cells
//! is read once; `Series::at` then answers the record for any position
//! along the line, before or after the source. Excel's AutoFill is the
//! model: numbers follow their trend, dates their step, a text with a
//! number counts on, month and day names go round, and everything else
//! repeats.

use crate::fill_text::{Counted, ListName, counted, named, prefers_long_months};
use crate::slot::{Input, Slot};
use crate::value::{Literal, Value};

const DAY_MS: f64 = 86_400_000.0;
const HOUR_MS: f64 = 3_600_000.0;

/// How a fill continues its source (R204).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FillMode {
    /// Every cell repeats.
    Copy,
    /// Excel's plain drag: series, where a number on its own repeats.
    Series,
    /// Excel's Ctrl-drag: series, where a number on its own counts up by 1.
    SeriesFromOne,
}

/// What a source cell is, for a series.
#[derive(Clone, Debug)]
enum SeriesKind {
    Number,
    Date,
    DateTime,
    Time,
    Duration,
    Counted(Counted),
    ListName(ListName),
}

/// The cells of a line that continue together: same shape, and for a text
/// the same words around the number, or the same list of names.
#[derive(Clone, Debug, PartialEq)]
enum Family {
    Number,
    Date,
    DateTime,
    Time,
    Duration,
    Counted(String, String, bool),
    ListName(usize),
}

/// How a family's values go on, by `x`: 0 for its first source cell, 1 for
/// its second, and on past the source (or below 0 before it).
#[derive(Clone, Debug)]
enum Trend {
    /// `start + step * x`.
    Line { start: f64, step: f64 },
    /// Whole months from a date: days since 1970, or milliseconds.
    Months { start: f64, step: i64, in_ms: bool },
}

#[derive(Clone, Debug)]
enum Course {
    /// The record repeats as it is: a formula, a plain text, a blank.
    Repeat,
    /// The record with its value from its family's trend.
    Step {
        shape: SeriesKind,
        family: usize,
        rank: usize,
    },
}

/// One line of a fill's source, ready to answer any position (R204).
pub(crate) struct Series {
    cells: Vec<Option<Slot>>,
    plans: Vec<Course>,
    /// Each family's size and trend.
    families: Vec<(usize, Trend)>,
}

impl Series {
    /// Reads a line of source cells, first to last; `None` is a blank.
    pub(crate) fn new(cells: Vec<Option<Slot>>, mode: FillMode) -> Series {
        let mut plans = vec![Course::Repeat; cells.len()];
        let mut families = Vec::new();
        if mode != FillMode::Copy {
            let long_months = prefers_long_months(cells.iter().flatten().filter_map(text_of));
            let shaped: Vec<Option<(SeriesKind, Family, f64)>> = cells
                .iter()
                .map(|cell| cell.as_ref().and_then(|slot| shape(slot, long_months)))
                .collect();
            let mut seen: Vec<Family> = Vec::new();
            for (shape, family, _) in shaped.iter().flatten() {
                if seen.contains(family) {
                    continue;
                }
                let values: Vec<f64> = shaped
                    .iter()
                    .flatten()
                    .filter(|(_, other, _)| other == family)
                    .map(|(_, _, value)| *value)
                    .collect();
                families.push((values.len(), trend(shape, &values, mode)));
                seen.push(family.clone());
            }
            let mut ranks = vec![0; seen.len()];
            for (index, cell) in shaped.into_iter().enumerate() {
                let Some((shape, family, _)) = cell else { continue };
                let family = seen.iter().position(|other| *other == family).unwrap_or(0);
                plans[index] = Course::Step {
                    shape,
                    family,
                    rank: ranks[family],
                };
                ranks[family] += 1;
            }
        }
        Series { cells, plans, families }
    }

    /// The record at `position` along the line: 0 is the first source cell,
    /// the source's length is the first cell after it, -1 the first before.
    /// `None` is a blank.
    pub(crate) fn at(&self, position: i64) -> Option<Slot> {
        let length = self.cells.len() as i64;
        if length == 0 {
            return None;
        }
        let index = position.rem_euclid(length) as usize;
        let round = position.div_euclid(length);
        let slot = self.cells[index].as_ref()?;
        let Course::Step { shape, family, rank } = &self.plans[index] else {
            return Some(slot.clone());
        };
        let (size, trend) = &self.families[*family];
        let x = *rank as i64 + round * *size as i64;
        let value = match trend {
            Trend::Line { start, step } => start + step * x as f64,
            Trend::Months { start, step, in_ms } => months_on(*start, step * x, *in_ms),
        };
        Some(Slot {
            input: Input::Value(Value::Literal(literal(shape, value))),
            ..slot.clone()
        })
    }
}

fn text_of(slot: &Slot) -> Option<&str> {
    match &slot.input {
        Input::Value(Value::Literal(Literal::Text(text))) => Some(text),
        _ => None,
    }
}

/// A cell's shape, its family and its value on the family's scale. A
/// formula, a plain text, a boolean, an error or a container has none.
fn shape(slot: &Slot, long_months: bool) -> Option<(SeriesKind, Family, f64)> {
    let Input::Value(Value::Literal(literal)) = &slot.input else {
        return None;
    };
    Some(match literal {
        Literal::Number(n) => (SeriesKind::Number, Family::Number, *n),
        Literal::Date(n) => (SeriesKind::Date, Family::Date, *n),
        Literal::DateTime(n) => (SeriesKind::DateTime, Family::DateTime, *n),
        Literal::Time(n) => (SeriesKind::Time, Family::Time, *n),
        Literal::Duration(n) => (SeriesKind::Duration, Family::Duration, *n),
        Literal::Boolean(_) => return None,
        Literal::Text(text) => {
            if let Some(name) = named(text, long_months) {
                let (list, index) = (name.list, name.index as f64);
                (SeriesKind::ListName(name), Family::ListName(list), index)
            } else {
                let found = counted(text)?;
                let family = Family::Counted(found.before.to_lowercase(), found.after.to_lowercase(), found.leading);
                let number = found.number as f64;
                (SeriesKind::Counted(found), family, number)
            }
        }
    })
}

/// A family's trend from its source values, in order.
fn trend(shape: &SeriesKind, values: &[f64], mode: FillMode) -> Trend {
    let start = values[0];
    if let [only] = values {
        let step = match shape {
            SeriesKind::Number if mode == FillMode::SeriesFromOne => 1.0,
            // Excel: a number on its own repeats; so does a duration.
            SeriesKind::Number | SeriesKind::Duration => 0.0,
            SeriesKind::Date | SeriesKind::Counted(_) | SeriesKind::ListName(_) => 1.0,
            SeriesKind::DateTime => DAY_MS,
            SeriesKind::Time => HOUR_MS,
        };
        return Trend::Line { start: *only, step };
    }
    match shape {
        SeriesKind::Date | SeriesKind::DateTime => {
            let in_ms = matches!(shape, SeriesKind::DateTime);
            if let Some(step) = month_step(values, in_ms) {
                return Trend::Months { start, step, in_ms };
            }
            line(values)
        }
        SeriesKind::ListName(name) => {
            // Names go round their list: the step is the one every pair of
            // neighbours agrees on, else they repeat.
            let size = name.size() as f64;
            let step = (values[1] - values[0]).rem_euclid(size);
            let agreed = values
                .windows(2)
                .all(|pair| (pair[1] - pair[0]).rem_euclid(size) == step);
            Trend::Line {
                start,
                step: if agreed { step } else { 0.0 },
            }
        }
        _ => line(values),
    }
}

/// Excel's linear trend: the values' own step when they share one, else the
/// least-squares line through them.
fn line(values: &[f64]) -> Trend {
    let step = values[1] - values[0];
    if values.windows(2).all(|pair| pair[1] - pair[0] == step) {
        return Trend::Line { start: values[0], step };
    }
    let count = values.len() as f64;
    let mean_x = (count - 1.0) / 2.0;
    let mean_y = values.iter().sum::<f64>() / count;
    let (mut over, mut under) = (0.0, 0.0);
    for (x, y) in values.iter().enumerate() {
        let dx = x as f64 - mean_x;
        over += dx * (y - mean_y);
        under += dx * dx;
    }
    let step = over / under;
    Trend::Line {
        start: mean_y - step * mean_x,
        step,
    }
}

/// Excel: dates on the same day of the month (and at the same time of day)
/// that are a steady number of months apart go on by months.
fn month_step(values: &[f64], in_ms: bool) -> Option<i64> {
    let parts: Vec<(i64, i64, f64)> = values
        .iter()
        .map(|&value| {
            let days = if in_ms { (value / DAY_MS).floor() } else { value.floor() };
            let rest = if in_ms { value - days * DAY_MS } else { value - days };
            let (year, month, day) = civil(days as i64);
            (year * 12 + month - 1, day, rest)
        })
        .collect();
    let (first, day, rest) = parts[0];
    let step = parts[1].0 - first;
    let steady = parts
        .iter()
        .enumerate()
        .all(|(index, part)| part.0 == first + step * index as i64 && part.1 == day && part.2 == rest);
    (steady && step != 0).then_some(step)
}

/// `start` moved by whole months, the day kept, or the month's last day
/// when the month is shorter.
fn months_on(start: f64, months: i64, in_ms: bool) -> f64 {
    let days = if in_ms { (start / DAY_MS).floor() } else { start.floor() };
    let rest = if in_ms { start - days * DAY_MS } else { start - days };
    let (year, month, day) = civil(days as i64);
    let total = year * 12 + month - 1 + months;
    let (year, month) = (total.div_euclid(12), total.rem_euclid(12) + 1);
    let moved = days_from_civil(year, month, day.min(month_length(year, month))) as f64;
    if in_ms { moved * DAY_MS + rest } else { moved + rest }
}

/// The literal a shape shows for a value on its family's scale.
fn literal(shape: &SeriesKind, value: f64) -> Literal {
    match shape {
        SeriesKind::Number => Literal::Number(fifteen_digits(value)),
        // A date is whole days; a trend between dates lands on one.
        SeriesKind::Date => Literal::Date(value.round()),
        SeriesKind::DateTime => Literal::DateTime(value.round()),
        // A time is a time of day: past midnight it starts again.
        SeriesKind::Time => Literal::Time(value.round().rem_euclid(DAY_MS)),
        SeriesKind::Duration => Literal::Duration(value.round()),
        SeriesKind::Counted(counted) => Literal::Text(counted.with(value.round() as i64).as_str().into()),
        SeriesKind::ListName(named) => Literal::Text(named.with(value.round() as i64).as_str().into()),
    }
}

/// Excel keeps 15 significant digits, so 0.1, 0.2 goes on as 0.3.
fn fifteen_digits(value: f64) -> f64 {
    if !value.is_finite() {
        return value;
    }
    format!("{value:.14e}").parse().unwrap_or(value)
}

/// The year, month (1 to 12) and day of a count of days since 1970-01-01.
pub(crate) fn civil(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted + 2) / 5 + 1;
    let month = if shifted < 10 { shifted + 3 } else { shifted - 9 };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

pub(crate) fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = year - i64::from(month <= 2);
    let era = year.div_euclid(400);
    let year_of_era = year.rem_euclid(400);
    let shifted = if month > 2 { month - 3 } else { month + 9 };
    let day_of_year = (153 * shifted + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

fn month_length(year: i64, month: i64) -> i64 {
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn r204_days_and_dates_agree_both_ways() {
        assert_eq!(civil(0), (1970, 1, 1));
        assert_eq!(civil(19_782), (2024, 2, 29));
        assert_eq!(civil(-1), (1969, 12, 31));
        for days in (-200_000..200_000).step_by(37) {
            let (year, month, day) = civil(days);
            assert_eq!(days_from_civil(year, month, day), days);
        }
    }
}
