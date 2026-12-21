//! R73: the order a Table sorts in by a field.
//!
//! Ascending: numbers; dates and datetimes on one timeline (a date counts as
//! midnight); times; durations; then text, case-folded (R87); then booleans,
//! FALSE before TRUE; then errors, all equal; then containers (Object, List,
//! Array, Table), all equal. Empty always comes last. Descending reverses
//! everything except Empty. The sort itself is stable.

use std::cmp::Ordering;

use crate::case::fold;
use crate::value::{Literal, Value};

/// Milliseconds in a day (R88: dates are days, datetimes milliseconds).
const DAY_MS: f64 = 86_400_000.0;

/// What a value sorts by.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum SortKey {
    Number(f64),
    /// A date or datetime, in milliseconds since 1970.
    Instant(f64),
    Time(f64),
    Duration(f64),
    Text(String),
    Boolean(bool),
    Error,
    Container,
    Empty,
}

impl SortKey {
    pub(crate) fn of(value: &Value) -> SortKey {
        match value {
            Value::Empty => SortKey::Empty,
            Value::Literal(literal) => match literal {
                Literal::Number(n) => SortKey::Number(*n),
                Literal::Date(days) => SortKey::Instant(days * DAY_MS),
                Literal::DateTime(ms) => SortKey::Instant(*ms),
                Literal::Time(ms) => SortKey::Time(*ms),
                Literal::Duration(ms) => SortKey::Duration(*ms),
                Literal::Text(text) => SortKey::Text(fold(text)),
                Literal::Boolean(b) => SortKey::Boolean(*b),
            },
            Value::Error(_) => SortKey::Error,
            Value::Object(_)
            | Value::List(_)
            | Value::Array(_)
            | Value::Table(_)
            | Value::Grid(_)
            | Value::Function(_) => SortKey::Container,
        }
    }

    /// The group's place in the ascending order.
    fn rank(&self) -> u8 {
        match self {
            SortKey::Number(_) => 0,
            SortKey::Instant(_) => 1,
            SortKey::Time(_) => 2,
            SortKey::Duration(_) => 3,
            SortKey::Text(_) => 4,
            SortKey::Boolean(_) => 5,
            SortKey::Error => 6,
            SortKey::Container => 7,
            SortKey::Empty => 8,
        }
    }
}

/// Compares two keys for a sort (R73). Empty stays last either way.
pub(crate) fn compare(a: &SortKey, b: &SortKey, descending: bool) -> Ordering {
    match (a, b) {
        (SortKey::Empty, SortKey::Empty) => return Ordering::Equal,
        (SortKey::Empty, _) => return Ordering::Greater,
        (_, SortKey::Empty) => return Ordering::Less,
        _ => {}
    }
    let ascending = a.rank().cmp(&b.rank()).then_with(|| match (a, b) {
        (SortKey::Number(x), SortKey::Number(y))
        | (SortKey::Instant(x), SortKey::Instant(y))
        | (SortKey::Time(x), SortKey::Time(y))
        | (SortKey::Duration(x), SortKey::Duration(y)) => x.partial_cmp(y).unwrap_or(Ordering::Equal),
        (SortKey::Text(x), SortKey::Text(y)) => x.cmp(y),
        (SortKey::Boolean(x), SortKey::Boolean(y)) => x.cmp(y),
        _ => Ordering::Equal,
    });
    if descending { ascending.reverse() } else { ascending }
}
