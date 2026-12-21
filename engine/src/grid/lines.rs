//! R42, R62, R64: rows and columns by position, and how inserting or deleting
//! them moves every position after them.
//!
//! `LineShift::position` is the one place a position is shifted. Grid cells,
//! row and column styles and sizes, and stored references (`shift.rs`) all go
//! through it, and the formula compiler (step 5) reuses it.

use std::collections::BTreeMap;

/// Rows or columns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    /// Rows.
    Rows,
    /// Columns.
    Columns,
}

impl Axis {
    /// How many lines a Grid has on this axis (R90).
    pub const fn limit(self) -> u32 {
        match self {
            Axis::Rows => crate::limits::GRID_ROWS,
            Axis::Columns => crate::limits::GRID_COLUMNS,
        }
    }
}

/// Lines inserted or deleted on one axis (R42). Positions count from 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineShift {
    /// `count` blank lines go in before `at`.
    Insert {
        /// The line the new ones go in before.
        at: u32,
        /// How many lines go in.
        count: u32,
    },
    /// `count` lines from `at` on are removed.
    Delete {
        /// The first line removed.
        at: u32,
        /// How many lines are removed.
        count: u32,
    },
}

/// Where a position goes when lines are inserted or deleted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shifted {
    /// The position after the change (the same one when nothing before it
    /// changed).
    To(u32),
    /// The position was in the deleted lines.
    Deleted,
    /// The insert pushes the position past the edge (R42, R90).
    PastEdge,
}

/// Where a span of lines goes when lines are inserted or deleted (R42).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpanShifted {
    /// The first and last line after the change.
    To(u32, u32),
    /// Every line of the span was deleted.
    Deleted,
    /// The insert pushes the span's end past the edge (R42, R90).
    PastEdge,
}

impl LineShift {
    /// R42: where a position on the shifted axis goes. `limit` is how many
    /// lines the axis has.
    pub fn position(self, position: u32, limit: u32) -> Shifted {
        match self {
            LineShift::Insert { at, count } if position >= at => match position.checked_add(count) {
                Some(moved) if moved < limit => Shifted::To(moved),
                _ => Shifted::PastEdge,
            },
            LineShift::Delete { at, count } if position >= at => {
                if position - at < count {
                    Shifted::Deleted
                } else {
                    Shifted::To(position - count)
                }
            }
            _ => Shifted::To(position),
        }
    }

    /// R42: where a span of lines from `first` to `last` goes, the way Excel
    /// moves a range. Lines inserted before `first` move it, lines inserted
    /// after `first` and up to `last` grow it. Deleting some of its lines takes
    /// them out; only when every line is deleted is it `Deleted`. A single cell
    /// is the span of one line, so it moves exactly as `position` says. This
    /// is the one function every stored reference moves through: named
    /// references, comment anchors and formula references.
    ///
    /// A copied mixed range can hold its ends crossed (`$A$2:C3` copied
    /// above row 2 reads rows 2 to 1, R55): it is the lines between them, so
    /// it moves as that span does, and each end keeps its side.
    pub fn span(self, first: u32, last: u32, limit: u32) -> SpanShifted {
        if first > last {
            return match self.span(last, first, limit) {
                SpanShifted::To(a, b) => SpanShifted::To(b, a),
                other => other,
            };
        }
        match self {
            LineShift::Insert { .. } => match (self.position(first, limit), self.position(last, limit)) {
                (Shifted::To(a), Shifted::To(b)) => SpanShifted::To(a, b),
                _ => SpanShifted::PastEdge,
            },
            LineShift::Delete { at, count } => {
                let end = at.saturating_add(count);
                if first >= at && last < end {
                    return SpanShifted::Deleted;
                }
                let first = match self.position(first, limit) {
                    Shifted::To(to) => to,
                    // The first lines are deleted: the span starts where they were.
                    _ => at,
                };
                let last = match self.position(last, limit) {
                    Shifted::To(to) => to,
                    // The last lines are deleted: the span ends before them.
                    _ => at - 1,
                };
                SpanShifted::To(first, last)
            }
        }
    }

    /// Checks the change fits the axis: lines inserted or deleted must lie
    /// inside it (R90). An insert of `count` lines at `at` needs room for them.
    pub(crate) fn fits(self, limit: u32) -> bool {
        let (LineShift::Insert { at, count } | LineShift::Delete { at, count }) = self;
        at < limit && at.checked_add(count).is_some_and(|end| end <= limit)
    }

    /// The first position this change can move.
    pub(crate) fn start(self) -> u32 {
        let (LineShift::Insert { at, .. } | LineShift::Delete { at, .. }) = self;
        at
    }
}

/// Something kept per row or per column, by position: a style id (R62) or a
/// size in 8 px steps (R219). Only lines that have one are stored.
#[derive(Clone, Debug)]
pub(crate) struct Lines<T> {
    map: BTreeMap<u32, T>,
}

impl<T> Default for Lines<T> {
    fn default() -> Lines<T> {
        Lines { map: BTreeMap::new() }
    }
}

impl<T: Copy> Lines<T> {
    pub(crate) fn get(&self, line: u32) -> Option<T> {
        self.map.get(&line).copied()
    }

    /// Sets or clears one line and hands back what it had.
    pub(crate) fn set(&mut self, line: u32, value: Option<T>) -> Option<T> {
        match value {
            Some(value) => self.map.insert(line, value),
            None => self.map.remove(&line),
        }
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = (u32, T)> + '_ {
        self.map.iter().map(|(&line, &value)| (line, value))
    }

    /// True when the change would push something stored past the edge.
    pub(crate) fn pushed_past_edge(&self, shift: LineShift, limit: u32) -> bool {
        self.map
            .range(shift.start()..)
            .any(|(&line, _)| shift.position(line, limit) == Shifted::PastEdge)
    }

    /// Moves every line after the change, and hands back the deleted ones.
    /// Check `pushed_past_edge` first: anything pushed past is dropped.
    pub(crate) fn shift(&mut self, shift: LineShift, limit: u32) -> Vec<(u32, T)> {
        let moved = self.map.split_off(&shift.start());
        let mut deleted = Vec::new();
        for (line, value) in moved {
            match shift.position(line, limit) {
                Shifted::To(to) => {
                    self.map.insert(to, value);
                }
                Shifted::Deleted => deleted.push((line, value)),
                Shifted::PastEdge => {}
            }
        }
        deleted
    }
}
