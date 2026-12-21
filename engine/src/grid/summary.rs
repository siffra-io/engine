//! A dense slice keeps a summary of every 32 rows, so a
//! function that adds, counts or compares numbers can take 32 rows at once.
//! A summary is worked out again from its 32 cells after every change, so it
//! never drifts from what the cells hold.

use crate::slot::{Input, Slot};
use crate::value::{Literal, Value};

/// Rows per summary.
pub(crate) const BLOCK: usize = 32;

/// What 32 rows hold: how many plain numbers (`Literal::Number`), their sum,
/// least and most, and whether anything else that isn't Empty is there (text,
/// another literal, an error, a container or a formula). A summary with
/// something else in it is never handed over; its cells are read one by one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Summary {
    /// How many numbers.
    pub count: u32,
    /// Their sum.
    pub sum: f64,
    /// The least of them.
    pub min: f64,
    /// The most of them.
    pub max: f64,
    pub(crate) mixed: bool,
}

impl Summary {
    pub(crate) const EMPTY: Summary = Summary {
        count: 0,
        sum: 0.0,
        min: f64::INFINITY,
        max: f64::NEG_INFINITY,
        mixed: false,
    };

    /// The summary of up to 32 seats, in row order.
    pub(crate) fn of(seats: &[Option<Slot>]) -> Summary {
        let mut summary = Summary::EMPTY;
        for slot in seats.iter().flatten() {
            match &slot.input {
                Input::Value(Value::Literal(Literal::Number(number))) => {
                    summary.count += 1;
                    summary.sum += number;
                    summary.min = summary.min.min(*number);
                    summary.max = summary.max.max(*number);
                }
                Input::Value(Value::Empty) => {}
                _ => summary.mixed = true,
            }
        }
        summary
    }

    /// Every summary of a slice's seats.
    pub(crate) fn all(seats: &[Option<Slot>]) -> Box<[Summary]> {
        seats.chunks(BLOCK).map(Summary::of).collect()
    }

    /// Works out the summary holding `offset` again.
    pub(crate) fn refresh(summaries: &mut [Summary], seats: &[Option<Slot>], offset: u32) {
        let block = offset as usize / BLOCK;
        let start = block * BLOCK;
        summaries[block] = Summary::of(&seats[start..(start + BLOCK).min(seats.len())]);
    }

    /// True when only plain numbers, or nothing, are in these rows.
    pub(crate) fn plain(&self) -> bool {
        !self.mixed
    }
}
