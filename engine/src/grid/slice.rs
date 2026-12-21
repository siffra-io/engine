//! R70, R71: one slice of a Grid, one column wide and `height` rows tall.
//!
//! A slice keeps only its filled cells, in row order, until it is mostly full.
//! Then it keeps a seat for every row. It goes back to keeping only its filled
//! cells once it falls to half the threshold, so a slice near the threshold
//! doesn't switch back and forth on every edit.

use crate::slot::Slot;
use crate::summary::{BLOCK, Summary};

/// The slice height and the fill threshold (R70, R71). The default is the
/// benchmark's pick (`benches/slices.rs`); other shapes exist for the benchmark
/// only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shape {
    /// log2 of the height, so a row splits into slice and offset by shifting.
    bits: u32,
    /// A slice with more filled cells than this keeps a seat for every row.
    dense_above: u32,
    /// A slice with seats goes back to filled cells only below this.
    sparse_below: u32,
}

impl Shape {
    /// R70: 1,024 rows. R71: a seat for every row once more than half full.
    pub const DEFAULT: Shape = Shape {
        bits: 10,
        dense_above: 512,
        sparse_below: 256,
    };

    /// A shape for the benchmark: a height that is a power of two from 64 to
    /// 65,536 rows, and a threshold in percent from 1 to 100. `None` otherwise.
    #[doc(hidden)]
    pub fn new(height: u32, percent: u32) -> Option<Shape> {
        let valid = height.is_power_of_two() && (64..=65_536).contains(&height) && (1..=100).contains(&percent);
        valid.then(|| {
            let dense_above = (u64::from(height) * u64::from(percent) / 100) as u32;
            Shape {
                bits: height.trailing_zeros(),
                dense_above,
                sparse_below: dense_above / 2,
            }
        })
    }

    /// How many rows a slice holds.
    pub const fn height(self) -> u32 {
        1 << self.bits
    }

    /// The slice a row is in, and its offset inside the slice.
    pub(crate) const fn split(self, row: u32) -> (u32, u32) {
        (row >> self.bits, row & ((1 << self.bits) - 1))
    }

    /// The first row of a slice.
    pub(crate) const fn first_row(self, index: u32) -> u32 {
        index << self.bits
    }
}

impl Default for Shape {
    fn default() -> Shape {
        Shape::DEFAULT
    }
}

/// One slice (R70). Offsets count rows from the slice's first row.
#[derive(Clone, Debug)]
pub(crate) enum Slice {
    /// Only the filled cells, sorted by offset (R71).
    Sparse(Vec<(u32, Slot)>),
    /// A seat for every row, how many are filled (R71), and a summary of
    /// every 32 rows.
    Dense(Box<[Option<Slot>]>, u32, Box<[Summary]>),
}

impl Slice {
    pub(crate) fn new() -> Slice {
        Slice::Sparse(Vec::new())
    }

    pub(crate) fn len(&self) -> usize {
        match self {
            Slice::Sparse(cells) => cells.len(),
            Slice::Dense(_, filled, _) => *filled as usize,
        }
    }

    pub(crate) fn get(&self, offset: u32) -> Option<&Slot> {
        match self {
            Slice::Sparse(cells) => cells
                .binary_search_by_key(&offset, |(at, _)| *at)
                .ok()
                .map(|found| &cells[found].1),
            Slice::Dense(seats, ..) => seats.get(offset as usize)?.as_ref(),
        }
    }

    /// Puts a filled cell and hands back the old one.
    pub(crate) fn put(&mut self, offset: u32, slot: Slot, shape: Shape) -> Option<Slot> {
        let old = match self {
            Slice::Sparse(cells) => match cells.binary_search_by_key(&offset, |(at, _)| *at) {
                Ok(found) => Some(std::mem::replace(&mut cells[found].1, slot)),
                Err(gap) => {
                    cells.insert(gap, (offset, slot));
                    None
                }
            },
            Slice::Dense(seats, filled, summaries) => {
                let old = seats[offset as usize].replace(slot);
                if old.is_none() {
                    *filled += 1;
                }
                Summary::refresh(summaries, seats, offset);
                old
            }
        };
        if old.is_none() && matches!(self, Slice::Sparse(_)) && self.len() > shape.dense_above as usize {
            self.make_dense(shape);
        }
        old
    }

    /// Takes a cell out and hands it back.
    pub(crate) fn take(&mut self, offset: u32, shape: Shape) -> Option<Slot> {
        let old = match self {
            Slice::Sparse(cells) => {
                let found = cells.binary_search_by_key(&offset, |(at, _)| *at).ok()?;
                let old = cells.remove(found).1;
                // Give memory back once the slice has emptied a lot.
                if cells.capacity() > 4 * cells.len().max(4) {
                    cells.shrink_to(cells.len() * 2);
                }
                Some(old)
            }
            Slice::Dense(seats, filled, summaries) => {
                let old = seats.get_mut(offset as usize)?.take();
                if old.is_some() {
                    *filled -= 1;
                    Summary::refresh(summaries, seats, offset);
                }
                old
            }
        };
        if old.is_some() && matches!(self, Slice::Dense(..)) && self.len() < shape.sparse_below as usize {
            self.make_sparse();
        }
        old
    }

    /// The filled cells with offsets from `from` up to, not including, `to`,
    /// in row order.
    pub(crate) fn range(&self, from: u32, to: u32) -> SliceCells<'_> {
        match self {
            Slice::Sparse(cells) => {
                let start = cells.partition_point(|(at, _)| *at < from);
                let end = cells.partition_point(|(at, _)| *at < to);
                SliceCells::Sparse(cells[start..end].iter())
            }
            Slice::Dense(seats, ..) => {
                let end = (to as usize).min(seats.len());
                let start = (from as usize).min(end);
                SliceCells::Dense(start as u32, seats[start..end].iter())
            }
        }
    }

    /// Every filled cell, by offset, emptying the slice.
    pub(crate) fn drain(self) -> Vec<(u32, Slot)> {
        match self {
            Slice::Sparse(cells) => cells,
            Slice::Dense(seats, ..) => seats
                .into_vec()
                .into_iter()
                .enumerate()
                .filter_map(|(at, seat)| seat.map(|slot| (at as u32, slot)))
                .collect(),
        }
    }

    /// The offset of the last filled cell. A slice is never empty (R70).
    pub(crate) fn last_offset(&self) -> Option<u32> {
        match self {
            Slice::Sparse(cells) => cells.last().map(|(at, _)| *at),
            Slice::Dense(seats, ..) => seats.iter().rposition(Option::is_some).map(|at| at as u32),
        }
    }

    #[cfg(test)]
    pub(crate) fn is_dense(&self) -> bool {
        matches!(self, Slice::Dense(..))
    }

    /// The heap memory the slice holds itself, in bytes, computed from its
    /// capacity. Values that cells
    /// point at (R24) aren't counted. For the benchmark.
    pub(crate) fn heap_bytes(&self) -> usize {
        match self {
            Slice::Sparse(cells) => cells.capacity() * size_of::<(u32, Slot)>(),
            Slice::Dense(seats, _, summaries) => {
                seats.len() * size_of::<Option<Slot>>() + summaries.len() * size_of::<Summary>()
            }
        }
    }

    /// The filled cells with offsets from `from` up to, not including, `to`,
    /// in row order, with every 32 rows that hold only plain numbers handed
    /// over as their summary instead. A sparse slice hands over
    /// only cells.
    pub(crate) fn summarized(&self, from: u32, to: u32, visit: &mut impl FnMut(Summarized<'_>)) {
        let Slice::Dense(seats, _, summaries) = self else {
            self.range(from, to)
                .for_each(|(offset, slot)| visit(Summarized::Cell(offset, slot)));
            return;
        };
        let to = (to as usize).min(seats.len());
        let mut at = (from as usize).min(to);
        while at < to {
            let block = &summaries[at / BLOCK];
            if at % BLOCK == 0 && at + BLOCK <= to && block.plain() {
                if block.count > 0 {
                    visit(Summarized::Summary(block));
                }
                at += BLOCK;
                continue;
            }
            if let Some(slot) = &seats[at] {
                visit(Summarized::Cell(at as u32, slot));
            }
            at += 1;
        }
    }

    fn make_dense(&mut self, shape: Shape) {
        let Slice::Sparse(cells) = std::mem::replace(self, Slice::new()) else {
            return;
        };
        let mut seats: Vec<Option<Slot>> = Vec::with_capacity(shape.height() as usize);
        seats.resize_with(shape.height() as usize, || None);
        let filled = cells.len() as u32;
        for (offset, slot) in cells {
            seats[offset as usize] = Some(slot);
        }
        let summaries = Summary::all(&seats);
        *self = Slice::Dense(seats.into_boxed_slice(), filled, summaries);
    }

    fn make_sparse(&mut self) {
        let cells = std::mem::replace(self, Slice::new()).drain();
        *self = Slice::Sparse(cells);
    }
}

/// What `Slice::summarized` hands over: a cell, or 32 rows' summary.
pub(crate) enum Summarized<'a> {
    Cell(u32, &'a Slot),
    Summary(&'a Summary),
}

/// The filled cells of part of a slice, in row order.
pub(crate) enum SliceCells<'a> {
    Sparse(std::slice::Iter<'a, (u32, Slot)>),
    Dense(u32, std::slice::Iter<'a, Option<Slot>>),
}

impl DoubleEndedIterator for SliceCells<'_> {
    fn next_back(&mut self) -> Option<Self::Item> {
        match self {
            SliceCells::Sparse(cells) => cells.next_back().map(|(at, slot)| (*at, slot)),
            SliceCells::Dense(at, seats) => loop {
                let last = *at + seats.len() as u32;
                let seat = seats.next_back()?;
                if let Some(slot) = seat {
                    break Some((last - 1, slot));
                }
            },
        }
    }
}

impl<'a> Iterator for SliceCells<'a> {
    type Item = (u32, &'a Slot);

    fn next(&mut self) -> Option<(u32, &'a Slot)> {
        match self {
            SliceCells::Sparse(cells) => cells.next().map(|(at, slot)| (*at, slot)),
            SliceCells::Dense(at, seats) => loop {
                let seat = seats.next()?;
                let offset = *at;
                *at += 1;
                if let Some(slot) = seat {
                    break Some((offset, slot));
                }
            },
        }
    }
}
