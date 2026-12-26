//! A section: the readers one block (or named item) has in one other block,
//! or in itself, kept as a small tree that follows the value's path (R45).
//! Each level has a "whole" list for readers of all of it, and, for a Grid,
//! an Array or a Table, an index of ranges by column. A reader is filed at
//! the deepest level its reference names.

use std::collections::BTreeMap;

use crate::address::Step;

use super::Rect;
use super::column::{Column, Span};

/// Ranges over more columns than this go in one list of their own instead of
/// one entry per column. 64 keeps a full-row read (16,384 columns) one entry,
/// and a typical table read (a few to a few dozen columns) in the columns.
pub(crate) const WIDE: u32 = 64;

/// The kind of position a step names. A Grid cell, an Array
/// element, a Table cell and a List item at the same row and column are
/// different positions: each kind is indexed on its own, so a read of one is
/// never taken for a read of another (a Grid reference in a Table, R43).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Lane {
    Cell,
    Element,
    Field,
    Item,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Level {
    /// Readers of the whole value at this level (and, for a List, of any
    /// part of it).
    pub(crate) whole: Vec<u32>,
    /// Ranges by kind of position.
    pub(crate) lanes: BTreeMap<Lane, Positions>,
    pub(crate) children: BTreeMap<Step, Level>,
}

/// The ranges of one kind of position at one level.
#[derive(Clone, Debug, Default)]
pub(crate) struct Positions {
    /// Ranges by column (a Table's columns are its field ids).
    pub(crate) columns: BTreeMap<u32, Column>,
    /// Ranges wider than `WIDE` columns.
    pub(crate) wide: Vec<(Rect, u32)>,
}

/// The kind, row and column a step stands for in its container's index: a
/// List's items are rows of column 0, a Table's columns its field ids.
pub(crate) fn position(step: Step) -> Option<(Lane, u32, u32)> {
    match step {
        Step::Cell(row, column) => Some((Lane::Cell, row, column)),
        Step::Element(row, column) => Some((Lane::Element, row, column)),
        Step::Field(field, row) => Some((Lane::Field, row, field.0)),
        Step::Item(item) => Some((Lane::Item, item, 0)),
        Step::Key(_) => None,
    }
}

#[cfg(test)]
impl Level {
    /// The entries of readers filed alone (not in a group), here and below.
    pub(crate) fn plain_entries(&self) -> usize {
        let plain = |entry: &u32| *entry & super::PLAIN != 0;
        let lanes = self.lanes.values().map(|positions| {
            let columns = positions.columns.values().map(Column::plain_entries).sum::<usize>();
            columns + positions.wide.iter().filter(|(_, entry)| plain(entry)).count()
        });
        self.whole.iter().filter(|entry| plain(entry)).count()
            + lanes.sum::<usize>()
            + self.children.values().map(Level::plain_entries).sum::<usize>()
    }
}

impl Positions {
    fn is_empty(&self) -> bool {
        self.columns.is_empty() && self.wide.is_empty()
    }

    fn add(&mut self, rect: &Rect, entry: u32) {
        if rect.columns.1 - rect.columns.0 >= WIDE {
            self.wide.push((*rect, entry));
            return;
        }
        for column in rect.columns.0..=rect.columns.1 {
            self.columns.entry(column).or_default().add(Span {
                first: rect.rows.0,
                last: rect.rows.1,
                entry,
            });
        }
    }

    fn remove(&mut self, rect: &Rect, entry: u32) {
        if rect.columns.1 - rect.columns.0 >= WIDE {
            if let Some(i) = self.wide.iter().position(|w| w.0 == *rect && w.1 == entry) {
                self.wide.swap_remove(i);
            }
            return;
        }
        for column in rect.columns.0..=rect.columns.1 {
            if let Some(index) = self.columns.get_mut(&column) {
                index.remove(Span {
                    first: rect.rows.0,
                    last: rect.rows.1,
                    entry,
                });
                if index.is_empty() {
                    self.columns.remove(&column);
                }
            }
        }
    }

    fn meeting(&self, area: &Rect, out: &mut Vec<u32>) {
        for (_, index) in self.columns.range(area.columns.0..=area.columns.1) {
            index.query(area.rows.0, area.rows.1, out);
        }
        out.extend(self.wide.iter().filter(|(rect, _)| rect.meets(area)).map(|w| w.1));
    }

    fn all(&self, out: &mut Vec<u32>) {
        for index in self.columns.values() {
            index.all(out);
        }
        out.extend(self.wide.iter().map(|w| w.1));
    }

    #[cfg(any(test, feature = "bench"))]
    fn bytes(&self) -> usize {
        self.wide.capacity() * 20 + self.columns.values().map(|c| c.bytes() + 48).sum::<usize>()
    }
}

impl Level {
    pub(crate) fn is_empty(&self) -> bool {
        self.whole.is_empty() && self.lanes.is_empty() && self.children.is_empty()
    }

    pub(crate) fn add_area(&mut self, lane: Lane, rect: &Rect, entry: u32) {
        self.lanes.entry(lane).or_default().add(rect, entry);
    }

    pub(crate) fn remove_area(&mut self, lane: Lane, rect: &Rect, entry: u32) {
        if let Some(positions) = self.lanes.get_mut(&lane) {
            positions.remove(rect, entry);
            if positions.is_empty() {
                self.lanes.remove(&lane);
            }
        }
    }

    pub(crate) fn remove_whole(&mut self, entry: u32) {
        if let Some(i) = self.whole.iter().position(|&e| e == entry) {
            self.whole.swap_remove(i);
        }
    }

    /// The entries of ranges of one kind that meet `area` (`area` may be
    /// one position).
    pub(crate) fn meeting(&self, lane: Lane, area: &Rect, out: &mut Vec<u32>) {
        if let Some(positions) = self.lanes.get(&lane) {
            positions.meeting(area, out);
        }
    }

    /// Every entry at this level and below it: for a change to the whole
    /// value. No recursion: values nest at most 16 levels (R134), but a
    /// Grid can have many cells with their own children.
    pub(crate) fn everything(&self, out: &mut Vec<u32>) {
        let mut stack = vec![self];
        while let Some(node) = stack.pop() {
            out.extend_from_slice(&node.whole);
            for positions in node.lanes.values() {
                positions.all(out);
            }
            stack.extend(node.children.values());
        }
    }

    /// The children of positions of one kind inside `area`, for a change to
    /// the area.
    pub(crate) fn inside(&self, lane: Lane, area: &Rect, out: &mut Vec<u32>) {
        for (step, child) in &self.children {
            if let Some((kind, row, column)) = position(*step)
                && kind == lane
                && area.contains(row, column)
            {
                child.everything(out);
            }
        }
    }

    #[cfg(any(test, feature = "bench"))]
    pub(crate) fn bytes(&self) -> usize {
        let mut total = 0;
        let mut stack = vec![self];
        while let Some(node) = stack.pop() {
            total += std::mem::size_of::<Level>()
                + node.whole.capacity() * 4
                + node.lanes.values().map(|p| p.bytes() + 48).sum::<usize>();
            stack.extend(node.children.values());
        }
        total
    }
}
