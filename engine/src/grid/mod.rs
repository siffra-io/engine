//! R20, R21, R70–R72: Grid, cells on A1 coordinates, stored in slices.

pub(crate) mod grid_lag;
pub(crate) mod grid_settle;
pub(crate) mod line_looks;
pub(crate) mod line_validations;
pub(crate) mod lines;
pub(crate) mod slice;
pub(crate) mod summary;

use std::collections::BTreeMap;
use std::ops::Range;

use crate::error::EngineError;
use crate::formula::{DETACHED, Formula};
use crate::grid_lag::{Lag, Waiting};
use crate::lines::{Axis, LineShift, Lines, Shifted};
use crate::slice::{Shape, Slice};
use crate::slot::{Input, Slot, StyleId, ValidationId, check_nested};

/// Cells on A1 coordinates; only filled cells are stored (R20). Rows and
/// columns count from 0 here: row 0, column 0 is A1. A cell whose record holds
/// nothing (Empty, no style, no validation) is not stored. Only a block's `data`
/// property can hold a Grid (R21).
///
/// Cells live in slices one column wide (R70), keyed by column and then by
/// slice. A slice exists only while something is in it. Grids can't be sorted
/// (R72): there is no sort here.
///
/// A Grid also keeps row and column styles (R62), row heights and column
/// widths in whole 8 px steps (R219), and row and column validations (R146),
/// by position.
#[derive(Clone, Debug)]
pub struct Grid {
    slices: BTreeMap<(u32, u32), Slice>,
    shape: Shape,
    filled: usize,
    /// How many cells hold a value of each depth above 0 (R90), so the Grid's
    /// depth stays known without visiting every cell.
    deep: BTreeMap<usize, usize>,
    row_styles: Lines<StyleId>,
    column_styles: Lines<StyleId>,
    row_sizes: Lines<u32>,
    column_sizes: Lines<u32>,
    row_validations: Lines<ValidationId>,
    column_validations: Lines<ValidationId>,
    /// Line shifts its formulas may not have had yet (`grid_lag.rs`).
    pub(crate) lag: Lag,
}

/// What deleting rows or columns took out, so the change can be recorded
/// (R31, R101), and the formulas a line change moved past undoing.
#[derive(Clone, Debug, Default)]
pub struct Removed {
    /// The deleted cells at their old positions: row, column.
    pub cells: Vec<((u32, u32), Slot)>,
    /// The deleted lines' styles, by old position (R62).
    pub styles: Vec<(u32, StyleId)>,
    /// The deleted lines' sizes in 4 px units, by old position (R64).
    pub sizes: Vec<(u32, u32)>,
    /// The deleted lines' validations, by old position (R146).
    pub validations: Vec<(u32, ValidationId)>,
    /// Formulas that moved with their cells, as they were before, by old
    /// position, when the opposite shift wouldn't bring them back: they read
    /// deleted lines, or may hold a reference off the grid. Undo puts
    /// them back (R42, `grid_lag.rs`).
    pub formulas: Vec<((u32, u32), Formula)>,
}

impl Default for Grid {
    fn default() -> Grid {
        Grid::new()
    }
}

impl Grid {
    /// An empty Grid.
    pub fn new() -> Grid {
        Grid::with_shape(Shape::DEFAULT)
    }

    /// A Grid with another slice height or threshold, for the benchmark.
    #[doc(hidden)]
    pub fn with_shape(shape: Shape) -> Grid {
        Grid {
            slices: BTreeMap::new(),
            shape,
            filled: 0,
            deep: BTreeMap::new(),
            row_styles: Lines::default(),
            column_styles: Lines::default(),
            row_sizes: Lines::default(),
            column_sizes: Lines::default(),
            row_validations: Lines::default(),
            column_validations: Lines::default(),
            lag: Lag::default(),
        }
    }

    /// Sets a cell and hands back the old record (R31). A cell can't hold a
    /// Grid (R21), and must be inside the limits (R90).
    /// A formula written has every line shift the Grid has had.
    pub fn set(&mut self, row: u32, column: u32, slot: Slot) -> Result<Option<Slot>, EngineError> {
        check_nested(&slot)?;
        check_cell(row, column)?;
        let slot = match slot.input {
            Input::Formula(formula) => {
                // One read from this Grid without `current` would put an
                // old tree back as if it had every shift.
                debug_assert!(
                    formula.stamp() == DETACHED || formula.stamp() >= self.lag.version(),
                    "a formula written back without its waiting shifts"
                );
                Slot {
                    input: Input::Formula(formula.stamped(self.lag.version())),
                    ..slot
                }
            }
            _ => slot,
        };
        if slot.is_blank() {
            Ok(self.take(row, column))
        } else {
            Ok(self.put(row, column, slot))
        }
    }

    /// The stored cell at a row and column, from 0.
    pub fn get(&self, row: u32, column: u32) -> Option<&Slot> {
        let (index, offset) = self.shape.split(row);
        self.slices.get(&(column, index))?.get(offset)
    }

    /// The filled cells, by column then row: the order slices keep them in.
    pub fn cells(&self) -> impl Iterator<Item = ((u32, u32), &Slot)> {
        self.slices.iter().flat_map(move |(&(column, index), slice)| {
            let first = self.shape.first_row(index);
            slice
                .range(0, self.shape.height())
                .map(move |(offset, slot)| ((first + offset, column), slot))
        })
    }

    /// The filled cells inside the rows and columns given, by column then row.
    /// Only the slices the rows cover are looked up: for each filled column in
    /// the range, one seek to its first slice there.
    pub fn range(&self, rows: Range<u32>, columns: Range<u32>) -> impl Iterator<Item = ((u32, u32), &Slot)> {
        let shape = self.shape;
        let mut wanted: Vec<(u32, u32, &Slice)> = Vec::new();
        if !rows.is_empty() && !columns.is_empty() {
            let (first, _) = shape.split(rows.start);
            let (last, _) = shape.split(rows.end - 1);
            let mut from = (columns.start, first);
            while let Some((&(column, index), _)) = self.slices.range(from..).next() {
                if column >= columns.end {
                    break;
                }
                if index < first {
                    from = (column, first);
                    continue;
                }
                // Every slice of this column is past the rows.
                if index > last {
                    from = (column + 1, first);
                    continue;
                }
                for (&(column, index), slice) in self.slices.range((column, index)..=(column, last)) {
                    wanted.push((column, index, slice));
                }
                from = (column + 1, first);
            }
        }
        wanted.into_iter().flat_map(move |(column, index, slice)| {
            let first = shape.first_row(index);
            let from = rows.start.saturating_sub(first);
            let to = (rows.end - first).min(shape.height());
            slice
                .range(from, to)
                .map(move |(offset, slot)| ((first + offset, column), slot))
        })
    }

    /// The slices of one column from row `first` to row `last`, in row
    /// order: each slice's first row, the offsets the rows cover in it (from,
    /// up to but not including to), and the slice.
    pub(crate) fn column_slices(
        &self,
        column: u32,
        first: u32,
        last: u32,
    ) -> impl DoubleEndedIterator<Item = (u32, u32, u32, &Slice)> {
        let shape = self.shape;
        let (from, to) = (shape.split(first).0, shape.split(last).0);
        self.slices
            .range((column, from)..=(column, to))
            .map(move |(&(_, index), slice)| {
                let start = shape.first_row(index);
                let (from, to) = (first.saturating_sub(start), (last + 1 - start).min(shape.height()));
                (start, from, to, slice)
            })
    }

    /// How many cells are stored.
    pub fn len(&self) -> usize {
        self.filled
    }

    /// Whether no cells are stored.
    pub fn is_empty(&self) -> bool {
        self.filled == 0
    }

    /// How deep the Grid's values nest: 1 for plain values.
    pub fn depth(&self) -> usize {
        1 + self.deep.keys().next_back().copied().unwrap_or(0)
    }

    /// How many slices exist (R70).
    pub fn slice_count(&self) -> usize {
        self.slices.len()
    }

    /// The heap memory the slices hold, in bytes, computed from their sizes and
    /// capacities, not measured from the allocator. Values the cells point at
    /// (R24) aren't counted. For the benchmark.
    #[doc(hidden)]
    pub fn heap_bytes(&self) -> usize {
        let per_entry = size_of::<((u32, u32), Slice)>();
        self.slices.values().map(|slice| per_entry + slice.heap_bytes()).sum()
    }

    /// Inserts or deletes lines, for the benchmark only. Changes go through
    /// `Document::apply`.
    #[cfg(feature = "bench")]
    pub fn shift_for_bench(&mut self, axis: Axis, shift: LineShift) -> Result<Removed, EngineError> {
        self.shift(axis, shift, None)
    }

    /// The rows that have a style (R62), in order.
    pub fn row_styles(&self) -> impl Iterator<Item = (u32, StyleId)> + '_ {
        self.row_styles.iter()
    }

    /// The columns that have a style (R62), in order.
    pub fn column_styles(&self) -> impl Iterator<Item = (u32, StyleId)> + '_ {
        self.column_styles.iter()
    }

    /// The rows with a height, in 8 px steps (R219).
    pub fn row_sizes(&self) -> impl Iterator<Item = (u32, u32)> + '_ {
        self.row_sizes.iter()
    }

    /// The columns with a width, in 8 px steps (R219).
    pub fn column_sizes(&self) -> impl Iterator<Item = (u32, u32)> + '_ {
        self.column_sizes.iter()
    }

    /// A row's style (R62).
    pub fn row_style(&self, row: u32) -> Option<StyleId> {
        self.row_styles.get(row)
    }

    /// A column's style (R62).
    pub fn column_style(&self, column: u32) -> Option<StyleId> {
        self.column_styles.get(column)
    }

    /// The rows that have a validation (R146), in order.
    pub fn row_validations(&self) -> impl Iterator<Item = (u32, ValidationId)> + '_ {
        self.row_validations.iter()
    }

    /// The columns that have a validation (R146), in order.
    pub fn column_validations(&self) -> impl Iterator<Item = (u32, ValidationId)> + '_ {
        self.column_validations.iter()
    }

    /// The validation a cell gets from its lines (R146): its row's, else its
    /// column's.
    pub fn line_validation(&self, row: u32, column: u32) -> Option<ValidationId> {
        self.row_validations
            .get(row)
            .or_else(|| self.column_validations.get(column))
    }

    /// A row's height in 8 px steps (R219). `None` is the default height.
    pub fn row_size(&self, row: u32) -> Option<u32> {
        self.row_sizes.get(row)
    }

    /// A column's width in 8 px steps (R219). `None` is the default width.
    pub fn column_size(&self, column: u32) -> Option<u32> {
        self.column_sizes.get(column)
    }

    /// Puts a cell's formula brought up to date in place (`grid_lag.rs`).
    pub(crate) fn restamp(&mut self, row: u32, column: u32, formula: Formula) {
        if let Some(slot) = self.get(row, column) {
            let slot = Slot {
                input: Input::Formula(formula),
                ..slot.clone()
            };
            self.put(row, column, slot);
        }
    }

    fn put(&mut self, row: u32, column: u32, slot: Slot) -> Option<Slot> {
        let (index, offset) = self.shape.split(row);
        let depth = slot.depth();
        let old = self
            .slices
            .entry((column, index))
            .or_insert_with(Slice::new)
            .put(offset, slot, self.shape);
        self.count_in(depth);
        match &old {
            Some(old) => self.count_out(old.depth()),
            None => self.filled += 1,
        }
        old
    }

    fn take(&mut self, row: u32, column: u32) -> Option<Slot> {
        let (index, offset) = self.shape.split(row);
        let slice = self.slices.get_mut(&(column, index))?;
        let old = slice.take(offset, self.shape)?;
        if slice.len() == 0 {
            // R70: a slice exists only while something is in it.
            self.slices.remove(&(column, index));
        }
        self.filled -= 1;
        self.count_out(old.depth());
        Some(old)
    }

    fn count_in(&mut self, depth: usize) {
        if depth > 0 {
            *self.deep.entry(depth).or_insert(0) += 1;
        }
    }

    fn count_out(&mut self, depth: usize) {
        if depth > 0
            && let Some(count) = self.deep.get_mut(&depth)
        {
            *count -= 1;
            if *count == 0 {
                self.deep.remove(&depth);
            }
        }
    }

    /// Takes every cell out of a slice that has left the map, with its old
    /// position.
    fn drain_slice(&mut self, column: u32, index: u32, slice: Slice, into: &mut Vec<((u32, u32), Slot)>) {
        let first = self.shape.first_row(index);
        self.filled -= slice.len();
        for (offset, slot) in slice.drain() {
            self.count_out(slot.depth());
            into.push(((first + offset, column), slot));
        }
    }

    /// True when the slice holding this cell keeps a seat for every row (R71).
    #[cfg(test)]
    pub(crate) fn is_dense(&self, row: u32, column: u32) -> bool {
        let (index, _) = self.shape.split(row);
        self.slices.get(&(column, index)).is_some_and(Slice::is_dense)
    }

    /// The styles, sizes and validations kept on one axis.
    fn lines(&mut self, axis: Axis) -> (&mut Lines<StyleId>, &mut Lines<u32>, &mut Lines<ValidationId>) {
        match axis {
            Axis::Rows => (&mut self.row_styles, &mut self.row_sizes, &mut self.row_validations),
            Axis::Columns => (
                &mut self.column_styles,
                &mut self.column_sizes,
                &mut self.column_validations,
            ),
        }
    }

    /// The last row or column holding a cell, if any. For rows, each filled
    /// column is visited once: its last slice, found from the keys, and only
    /// that slice's last cell.
    fn last_filled(&self, axis: Axis) -> Option<u32> {
        match axis {
            Axis::Columns => self.slices.keys().next_back().map(|&(column, _)| column),
            Axis::Rows => {
                let mut last = None;
                let mut next = self.slices.keys().next().map(|&(column, _)| column);
                while let Some(column) = next {
                    if let Some((&(_, index), slice)) = self.slices.range((column, 0)..=(column, u32::MAX)).next_back()
                    {
                        let row = slice.last_offset().map(|offset| self.shape.first_row(index) + offset);
                        last = last.max(row);
                    }
                    next = self
                        .slices
                        .range((column + 1, 0)..)
                        .next()
                        .map(|(&(column, _), _)| column);
                }
                last
            }
        }
    }
}

/// Changes, crate-only: the outside world goes through `Document::apply` (step 8).
impl Grid {
    /// Sets or clears a row's style (R62) and hands back the old one.
    pub(crate) fn set_row_style(&mut self, row: u32, style: Option<StyleId>) -> Result<Option<StyleId>, EngineError> {
        check_line(Axis::Rows, row)?;
        Ok(self.row_styles.set(row, style))
    }

    /// Sets or clears a column's style (R62) and hands back the old one.
    pub(crate) fn set_column_style(
        &mut self,
        column: u32,
        style: Option<StyleId>,
    ) -> Result<Option<StyleId>, EngineError> {
        check_line(Axis::Columns, column)?;
        Ok(self.column_styles.set(column, style))
    }

    /// Sets or clears a row's (`Axis::Rows`) or column's validation (R146)
    /// and hands back the old one.
    pub(crate) fn set_line_validation(
        &mut self,
        axis: Axis,
        line: u32,
        validation: Option<ValidationId>,
    ) -> Result<Option<ValidationId>, EngineError> {
        check_line(axis, line)?;
        Ok(match axis {
            Axis::Rows => self.row_validations.set(line, validation),
            Axis::Columns => self.column_validations.set(line, validation),
        })
    }

    /// Sets or clears a row's height in whole 8 px steps, up to 255 (R219).
    pub(crate) fn set_row_size(&mut self, row: u32, units: Option<u32>) -> Result<Option<u32>, EngineError> {
        check_line(Axis::Rows, row)?;
        Ok(self.row_sizes.set(row, crate::limits::line_size(units)?))
    }

    /// Sets or clears a column's width in whole 8 px steps, up to 255 (R219).
    pub(crate) fn set_column_size(&mut self, column: u32, units: Option<u32>) -> Result<Option<u32>, EngineError> {
        check_line(Axis::Columns, column)?;
        Ok(self.column_sizes.set(column, crate::limits::line_size(units)?))
    }

    /// R42: true when inserting would push a cell, a style or a size past the
    /// edge (R90). A change that doesn't fit the axis is `out_of_range`.
    pub(crate) fn check_shift(&self, axis: Axis, shift: LineShift) -> Result<(), EngineError> {
        let limit = axis.limit();
        if !shift.fits(limit) {
            return Err(EngineError::OutOfRange);
        }
        let (styles, sizes, validations) = match axis {
            Axis::Rows => (&self.row_styles, &self.row_sizes, &self.row_validations),
            Axis::Columns => (&self.column_styles, &self.column_sizes, &self.column_validations),
        };
        let cells = self
            .last_filled(axis)
            .is_some_and(|last| shift.position(last, limit) == Shifted::PastEdge);
        if cells
            || styles.pushed_past_edge(shift, limit)
            || sizes.pushed_past_edge(shift, limit)
            || validations.pushed_past_edge(shift, limit)
        {
            // Changes nothing.
            return Err(EngineError::OutOfRange);
        }
        Ok(())
    }

    /// Inserts or deletes rows or columns (R42). Every cell, style and size
    /// after them moves; inserted lines start blank (R62). An insert that would
    /// push something past the edge answers `out_of_range` and changes nothing.
    /// Hands back what a delete took out.
    ///
    /// With `waiting`, the formulas that move keep their trees and the shift
    /// waits for them (`grid_lag.rs`). Without, there must be none waiting:
    /// the caller rewrites the formulas.
    pub(crate) fn shift(
        &mut self,
        axis: Axis,
        shift: LineShift,
        waiting: Option<Waiting>,
    ) -> Result<Removed, EngineError> {
        self.check_shift(axis, shift)?;
        debug_assert!(
            waiting.is_some() || self.lag.len() == 0,
            "an eager shift with shifts waiting"
        );
        let limit = axis.limit();
        let (styles, sizes, validations) = self.lines(axis);
        let mut removed = Removed {
            styles: styles.shift(shift, limit),
            sizes: sizes.shift(shift, limit),
            validations: validations.shift(shift, limit),
            cells: Vec::new(),
            formulas: Vec::new(),
        };

        match axis {
            // R42: whole slices move to another column. Nothing inside them is
            // touched, so the cost grows with the columns, not the cells.
            Axis::Columns => {
                let moved = self.slices.split_off(&(shift.start(), 0));
                for ((column, index), slice) in moved {
                    match shift.position(column, limit) {
                        Shifted::To(to) => {
                            self.slices.insert((to, index), slice);
                        }
                        Shifted::Deleted => self.drain_slice(column, index, slice, &mut removed.cells),
                        // Ruled out by `check_shift`.
                        Shifted::PastEdge => {}
                    }
                }
            }
            // A row change crosses slice edges, so cells are put back one by
            // one. Measured by the benchmark, not optimised (gate 3).
            Axis::Rows => {
                let (first, _) = self.shape.split(shift.start());
                let keys: Vec<(u32, u32)> = self
                    .slices
                    .keys()
                    .filter(|(_, index)| *index >= first)
                    .copied()
                    .collect();
                let mut cells = Vec::new();
                for key in keys {
                    if let Some(((column, index), slice)) = self.slices.remove_entry(&key) {
                        self.drain_slice(column, index, slice, &mut cells);
                    }
                }
                for ((row, column), slot) in cells {
                    match shift.position(row, limit) {
                        Shifted::To(to) => {
                            self.put(to, column, slot);
                        }
                        Shifted::Deleted => removed.cells.push(((row, column), slot)),
                        // Ruled out by `check_shift`.
                        Shifted::PastEdge => {}
                    }
                }
            }
        }
        // What a delete takes out is as it reads now: it may go back later,
        // when this Grid's shifts are not the same.
        for ((row, column), slot) in &mut removed.cells {
            if let Input::Formula(formula) = &slot.input {
                slot.input = Input::Formula(self.current(*row, *column, formula).detached());
            }
        }
        if let Some(waiting) = waiting {
            self.lag.push(waiting);
        }
        Ok(removed)
    }
}

/// R90: a cell inside the limits.
fn check_cell(row: u32, column: u32) -> Result<(), EngineError> {
    check_line(Axis::Rows, row)?;
    check_line(Axis::Columns, column)
}

/// R90: a row or column inside the limits.
fn check_line(axis: Axis, line: u32) -> Result<(), EngineError> {
    if line < axis.limit() {
        Ok(())
    } else {
        Err(EngineError::OutOfRange)
    }
}
