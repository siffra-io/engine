//! The search every lookup function shares. A function reads its
//! key and its positions (`Call::positions`), picks how to match and in what
//! order, and gets back the position found along one line. It then reads
//! what corresponds there with `Positional::get`, `row` or `column`.
//!
//! Matching is typed (R136): a key finds only values of its own kind, text
//! without case (R87), and an Empty key finds only Empty positions. Errors
//! and containers in the line never match and never stop a search. Every
//! order gives the same answer on data sorted the way it expects.

use std::cmp::Ordering;
use std::ops::ControlFlow;

use unicase::UniCase;

use crate::case::fold;
use crate::error::EngineError;
use crate::formula_functions::criteria::{WildcardPart, compile_pattern, wildcard};
use crate::positions::{Positional, Track};
use crate::value::{Literal, Value};

/// What counts as a match.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Matching {
    /// The key itself.
    Exact,
    /// The key, or else the largest value of its kind below it.
    ExactOrSmaller,
    /// The key, or else the smallest value of its kind above it.
    ExactOrLarger,
    /// A Text key is a pattern: `*` any run, `?` one character, `~` before
    /// either (or `~`) the character itself, without case (R167's patterns).
    /// Any other key matches exactly.
    Wildcard,
}

/// In what order the line is searched.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    /// First to last: of equal matches, the first wins.
    Forward,
    /// Last to first: of equal matches, the last wins.
    Reverse,
    /// A halving search over data sorted ascending, kind by kind (numbers,
    /// dates, datetimes, times, durations, text, booleans, then errors and
    /// containers), Empty last. Of equal matches, the first wins. On data
    /// that isn't sorted the answer is unspecified, though always the same.
    Ascending,
    /// As `Ascending`, over data sorted descending (Empty still last).
    Descending,
}

/// What a search found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Found {
    /// The position along the line, from 0.
    At(usize),
    /// Nothing matches. An error key always ends here: functions give it
    /// back before they search.
    Missing,
    /// The search can't be made, with a reason code for the function's
    /// error: `wildcard_sorted` (wildcards with a sorted order) or
    /// `expected_scalar_key` (a container as the key).
    Refused(&'static str),
}

/// The key, ready to compare.
enum Key<'k> {
    Empty,
    Literal(&'k Literal),
    Pattern(Vec<WildcardPart>),
}

impl Positional<'_> {
    /// Searches one line for `key`.
    pub fn search(&self, line: Track, key: &Value, how: Matching, order: Order) -> Result<Found, EngineError> {
        let sorted = matches!(order, Order::Ascending | Order::Descending);
        let key = match key {
            Value::Empty => Key::Empty,
            Value::Error(_) => return Ok(Found::Missing),
            Value::Literal(Literal::Text(text)) if how == Matching::Wildcard && text.contains(['*', '?', '~']) => {
                if sorted {
                    return Ok(Found::Refused("wildcard_sorted"));
                }
                Key::Pattern(compile_pattern(text))
            }
            Value::Literal(literal) => {
                if sorted && how == Matching::Wildcard {
                    return Ok(Found::Refused("wildcard_sorted"));
                }
                Key::Literal(literal)
            }
            _ => return Ok(Found::Refused("expected_scalar_key")),
        };
        if sorted {
            return self.halving(line, &key, how, order == Order::Descending);
        }
        let reverse = order == Order::Reverse;
        match key {
            Key::Empty => self.first_empty(line, reverse),
            Key::Pattern(pattern) => self.first(line, reverse, &mut |value| match value {
                Value::Literal(Literal::Text(text)) => {
                    wildcard(&pattern, &fold(text).encode_utf16().collect::<Vec<_>>())
                }
                _ => false,
            }),
            Key::Literal(key) => match how {
                // From the index this call made (R247), or the run's index of
                // this column, when there is one.
                Matching::Exact | Matching::Wildcard => match self
                    .own
                    .find(self, line, key)
                    .or_else(|| self.index(line).map(|index| index.find(key)))
                {
                    Some(place) => Ok(match place {
                        Some((first, last)) => Found::At(if reverse { last } else { first } as usize),
                        None => Found::Missing,
                    }),
                    None => {
                        let mut read = 0;
                        let found = self.first(line, reverse, &mut |value| {
                            read += 1;
                            equal(key, value)
                        });
                        self.own.count(line, read);
                        found
                    }
                },
                Matching::ExactOrSmaller | Matching::ExactOrLarger => {
                    self.nearest(line, reverse, key, how == Matching::ExactOrSmaller)
                }
            },
        }
    }

    /// The first position, in the order given, whose value matches.
    fn first(&self, line: Track, reverse: bool, matches: &mut dyn FnMut(&Value) -> bool) -> Result<Found, EngineError> {
        let mut found = Found::Missing;
        self.scan(line, reverse, &mut |at, value| {
            if matches(value) {
                found = Found::At(at);
                return ControlFlow::Break(());
            }
            ControlFlow::Continue(())
        })?;
        Ok(found)
    }

    /// The first position holding nothing: the first one `scan` leaves out.
    fn first_empty(&self, line: Track, reverse: bool) -> Result<Found, EngineError> {
        let length = self.len(line);
        // The next position expected, counted in the search's own order.
        let mut next = 0usize;
        let mut gap = None;
        self.scan(line, reverse, &mut |at, _| {
            let step = if reverse { length - 1 - at } else { at };
            if step > next {
                gap = Some(next);
                return ControlFlow::Break(());
            }
            next = step + 1;
            ControlFlow::Continue(())
        })?;
        let step = match gap {
            Some(step) => step,
            None if next < length => next,
            None => return Ok(Found::Missing),
        };
        Ok(Found::At(if reverse { length - 1 - step } else { step }))
    }

    /// The key, or the nearest value of its kind on the side asked for. The
    /// whole line is read unless the key itself is found.
    fn nearest(&self, line: Track, reverse: bool, key: &Literal, smaller: bool) -> Result<Found, EngineError> {
        let mut best: Option<(usize, Value)> = None;
        let mut exact = None;
        self.scan(line, reverse, &mut |at, value| {
            let Some(ordering) = compare(value, key) else {
                return ControlFlow::Continue(());
            };
            if ordering == Ordering::Equal {
                exact = Some(at);
                return ControlFlow::Break(());
            }
            let wanted = if smaller { Ordering::Less } else { Ordering::Greater };
            if ordering != wanted {
                return ControlFlow::Continue(());
            }
            // Only a strictly nearer value replaces the one kept: of equal
            // values, the first in the order wins.
            let nearer = match &best {
                None => true,
                Some((_, kept)) => matches!(
                    (compare(value, literal(kept)), smaller),
                    (Some(Ordering::Greater), true) | (Some(Ordering::Less), false)
                ),
            };
            if nearer {
                best = Some((at, value.clone()));
            }
            ControlFlow::Continue(())
        })?;
        Ok(match (exact, best) {
            (Some(at), _) | (None, Some((at, _))) => Found::At(at),
            (None, None) => Found::Missing,
        })
    }

    /// The halving search for `Order::Ascending` and `Order::Descending`.
    fn halving(&self, line: Track, key: &Key<'_>, how: Matching, descending: bool) -> Result<Found, EngineError> {
        let length = self.len(line);
        let at = |position: usize| match line {
            Track::Row(row) => self.get(row, position),
            Track::Column(column) => self.get(position, column),
        };
        let key = match key {
            Key::Literal(key) => *key,
            // Empty sorts last either way: the first Empty position.
            _ => {
                let first = lower_bound(length, &mut |p| Ok(at(p)?.is_empty()))?;
                return Ok(if first < length {
                    Found::At(first)
                } else {
                    Found::Missing
                });
            }
        };
        let probe = Value::Literal(key.clone());
        // The first position not sorted before `target`.
        let not_before = |target: &Value| -> Result<usize, EngineError> {
            lower_bound(length, &mut |p| {
                Ok(sort_order(&at(p)?, target, descending) != Ordering::Less)
            })
        };
        let lower = not_before(&probe)?;
        if lower < length && compare(&at(lower)?, key) == Some(Ordering::Equal) {
            return Ok(Found::At(lower));
        }
        // No exact match: the nearest value sits on one side of `lower`.
        let after = match (how, descending) {
            (Matching::ExactOrSmaller, true) | (Matching::ExactOrLarger, false) => true,
            (Matching::ExactOrSmaller, false) | (Matching::ExactOrLarger, true) => false,
            _ => return Ok(Found::Missing),
        };
        let candidate = if after {
            (lower < length).then_some(lower)
        } else {
            lower.checked_sub(1)
        };
        let Some(candidate) = candidate else {
            return Ok(Found::Missing);
        };
        let value = at(candidate)?;
        let wanted = if how == Matching::ExactOrSmaller {
            Ordering::Less
        } else {
            Ordering::Greater
        };
        if compare(&value, key) != Some(wanted) {
            return Ok(Found::Missing);
        }
        // Of equal values, the first.
        Ok(Found::At(if after { candidate } else { not_before(&value)? }))
    }
}

/// The first position in `0..length` where `past` is true, for a `past`
/// that is false and then true.
fn lower_bound(length: usize, past: &mut dyn FnMut(usize) -> Result<bool, EngineError>) -> Result<usize, EngineError> {
    let (mut low, mut high) = (0, length);
    while low < high {
        let middle = low + (high - low) / 2;
        if past(middle)? {
            high = middle;
        } else {
            low = middle + 1;
        }
    }
    Ok(low)
}

fn literal(value: &Value) -> &Literal {
    match value {
        Value::Literal(literal) => literal,
        _ => unreachable!("only literals are kept"),
    }
}

/// Typed equality: the same kind and the same value, text without case.
fn equal(key: &Literal, value: &Value) -> bool {
    compare(value, key) == Some(Ordering::Equal)
}

/// How a value compares with the key, when it is of the key's kind.
fn compare(value: &Value, key: &Literal) -> Option<Ordering> {
    let Value::Literal(value) = value else {
        return None;
    };
    match (value, key) {
        (Literal::Number(a), Literal::Number(b))
        | (Literal::Date(a), Literal::Date(b))
        | (Literal::Time(a), Literal::Time(b))
        | (Literal::DateTime(a), Literal::DateTime(b))
        | (Literal::Duration(a), Literal::Duration(b)) => a.partial_cmp(b),
        (Literal::Boolean(a), Literal::Boolean(b)) => Some(a.cmp(b)),
        (Literal::Text(a), Literal::Text(b)) => Some(UniCase::new(&**a).cmp(&UniCase::new(&**b))),
        _ => None,
    }
}

/// The order sorted searches expect: kind by kind, then by value, Empty
/// last whichever way.
fn sort_order(value: &Value, key: &Value, descending: bool) -> Ordering {
    let rank = |value: &Value| match value {
        Value::Literal(Literal::Number(_)) => 0,
        Value::Literal(Literal::Date(_)) => 1,
        Value::Literal(Literal::DateTime(_)) => 2,
        Value::Literal(Literal::Time(_)) => 3,
        Value::Literal(Literal::Duration(_)) => 4,
        Value::Literal(Literal::Text(_)) => 5,
        Value::Literal(Literal::Boolean(_)) => 6,
        Value::Error(_) => 7,
        Value::Empty => 9,
        _ => 8,
    };
    let (a, b) = (rank(value), rank(key));
    if a == 9 || b == 9 {
        return a.cmp(&b);
    }
    let ordering = a.cmp(&b).then_with(|| match key {
        Value::Literal(key) => compare(value, key).unwrap_or(Ordering::Equal),
        _ => Ordering::Equal,
    });
    if descending { ordering.reverse() } else { ordering }
}
