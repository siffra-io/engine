//! R42: the line shifts a Grid's own formulas haven't had yet.
//!
//! A row or column insert or delete moves a Grid's cells straight away, but
//! the formulas that move with them keep their trees: the Grid notes the
//! shift (`Waiting`), and each formula is brought up to date when it is next
//! read, through `Grid::current`. A formula's stamp says how many of the
//! Grid's shifts its tree has (`Formula::stamp`); a formula written into a
//! cell has them all. Formulas that don't move with the cells (the rest of
//! the document, and formulas inside cell values) are rewritten when the
//! shift happens, as before.
//!
//! A shift waits only for the formulas whose cells it moves. Every other
//! formula it changes is rewritten when it is made, and recorded as before.
//!
//! Undo and redo play the shift again, the opposite way for undo, and that
//! waits too. A formula the opposite shift wouldn't bring back exactly (it
//! reads deleted lines, or holds a reference off the grid) is kept in the
//! record as it was (`Removed::formulas`) and put back by undo.
//!
//! Every formula read in a Grid cell goes through `Grid::current`, so what
//! anything reads is exactly what the rewrite at the time would have made.
//! After `MAX_WAITING` shifts every formula is brought up to date and the
//! list starts again (`Document::settle_grid`, in `grid_settle.rs`).

use std::borrow::Cow;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::address::{Address, KeyId, Step};
use crate::document::BlockId;
use crate::formula::{Coord, Extent, Formula, FormulaRef, Node, RangePart, RefStep};
use crate::grid::Grid;
use crate::lines::{Axis, LineShift};
use crate::names::NameId;
use crate::shared::Shared;
use crate::shift::{Leads, shift_formula_reference};
use crate::slot::{Input, Slot};

/// How many shifts a Grid keeps waiting before it brings every formula up
/// to date.
pub(crate) const MAX_WAITING: usize = 50;

/// One line shift a Grid's formulas may not have had yet: everything the
/// rewrite at the time would have used.
#[derive(Clone, Debug)]
pub(crate) struct Waiting {
    /// The block whose Grid this was, and the `data` key's id.
    pub(crate) block: BlockId,
    pub(crate) data: KeyId,
    pub(crate) axis: Axis,
    pub(crate) shift: LineShift,
    /// The named items that led to the block or its Grid then.
    pub(crate) names: Vec<(NameId, Leads)>,
}

/// A Grid's waiting shifts. `base` counts the shifts every formula has had
/// (they are no longer kept). `work` counts the shifts reads have brought
/// formulas through since: once it passes the Grid's cell count, reading
/// lazily has cost as much as rewriting every formula, and the Grid settles
/// (`Document::settle_busy`, in `grid_settle.rs`).
#[derive(Debug, Default)]
pub(crate) struct Lag {
    base: u32,
    waiting: Vec<Waiting>,
    work: AtomicU64,
}

impl Clone for Lag {
    fn clone(&self) -> Lag {
        Lag {
            base: self.base,
            waiting: self.waiting.clone(),
            work: AtomicU64::new(self.work.load(Ordering::Relaxed)),
        }
    }
}

impl Lag {
    /// The shifts so far: the stamp of a formula that has them all.
    pub(crate) fn version(&self) -> u32 {
        self.base + self.waiting.len() as u32
    }

    pub(crate) fn len(&self) -> usize {
        self.waiting.len()
    }

    pub(crate) fn push(&mut self, waiting: Waiting) {
        self.waiting.push(waiting);
    }

    /// Every formula has had every shift: none is kept.
    pub(crate) fn clear(&mut self) {
        self.base = self.version();
        self.waiting.clear();
        *self.work.get_mut() = 0;
    }
}

/// Whether a formula in cell `row`, `column` may hold a reference off the
/// grid (written `#REF!`), on either axis: such a reference is left as
/// it is when its formula moves, and the graph files nothing for it, so the
/// opposite shift may not bring the formula back. Such a formula is kept as
/// it was for undo (`Removed::formulas`). `tree` is the stored tree, which
/// may lag: a reference off the grid now has the offset it had then, so the
/// answer is never a wrong no.
pub(crate) fn may_be_off_grid(tree: &Node, (row, column): (u32, u32)) -> bool {
    let off = |coord: Coord, axis: Axis| match coord {
        Coord::Relative(offset) => {
            let line = if axis == Axis::Rows { row } else { column };
            let at = i64::from(line) + offset;
            at < 0 || at >= i64::from(axis.limit())
        }
        Coord::Absolute(_) => false,
    };
    let extent = |extent: Extent, axis: Axis| match extent {
        Extent::Lines(first, last) => off(first, axis) || off(last, axis),
        Extent::Whole => false,
    };
    tree.references().into_iter().any(|reference| {
        let cells = reference.path.iter().any(|step| match step {
            RefStep::Cell(cell) => off(cell.row, Axis::Rows) || off(cell.column, Axis::Columns),
            _ => false,
        });
        cells
            || matches!(reference.range, Some(RangePart::Cells { rows, columns })
                if extent(rows, Axis::Rows) || extent(columns, Axis::Columns))
    })
}

/// `may_be_off_grid` for the formula in the cell of `grid` at `at`, a path
/// from the block (`data`, then the cell). A stored tree that lags can say
/// yes for a reference that is on the grid (its cell has moved and its
/// offset hasn't), so a yes is asked again of the formula as it reads now.
/// A no needs no second look: a shift leaves lines with an end off the grid
/// as they are, and what it does rewrite it puts on the grid, so a reference
/// off the grid now still has its stored offset.
pub(crate) fn kept_for_undo(grid: &Grid, at: &Address) -> bool {
    let [_, Step::Cell(row, column)] = at.path[..] else {
        return false;
    };
    match grid.get(row, column) {
        Some(Slot {
            input: Input::Formula(formula),
            ..
        }) => {
            may_be_off_grid(formula.tree(), (row, column))
                && grid
                    .caught_up(row, column, formula)
                    .is_none_or(|now| may_be_off_grid(now.tree(), (row, column)))
        }
        _ => false,
    }
}

/// Where a cell was before a shift, given where it is after.
fn before(waiting: &Waiting, (row, column): (u32, u32)) -> (u32, u32) {
    let line = if waiting.axis == Axis::Rows { row } else { column };
    let line = match waiting.shift {
        LineShift::Insert { at, count } if line >= at => {
            // A cell in the inserted lines was written after the shift, so
            // its formula has it: never asked for.
            debug_assert!(line - at >= count, "a cell inserted by a shift it hasn't had");
            line.saturating_sub(count).max(at)
        }
        LineShift::Delete { at, count } if line >= at => line + count,
        _ => line,
    };
    if waiting.axis == Axis::Rows {
        (line, column)
    } else {
        (row, line)
    }
}

impl Grid {
    /// How many shifts are waiting.
    pub(crate) fn waiting(&self) -> usize {
        self.lag.len()
    }

    /// The stamp of a formula that has every shift.
    pub(crate) fn version(&self) -> u32 {
        self.lag.version()
    }

    /// Whether reads have brought formulas through as many shifts as the
    /// Grid has cells: settling now costs no more than they did.
    pub(crate) fn busy(&self) -> bool {
        self.lag.len() > 0 && self.lag.work.load(Ordering::Relaxed) >= self.len().max(1) as u64
    }

    /// The formula in cell `row`, `column` as it reads now: `formula` with
    /// every shift it hasn't had (R42). The one place a stored Grid formula
    /// is brought up to date; everything that reads one goes through here.
    pub(crate) fn current(&self, row: u32, column: u32, formula: &Formula) -> Formula {
        self.caught_up(row, column, formula).unwrap_or_else(|| formula.clone())
    }

    /// `current`, or `None` when the formula has every shift already.
    pub(crate) fn caught_up(&self, row: u32, column: u32, formula: &Formula) -> Option<Formula> {
        let version = self.lag.version();
        if formula.stamp() >= version {
            return None;
        }
        debug_assert!(
            formula.stamp() >= self.lag.base,
            "a formula older than its Grid's shifts"
        );
        let from = formula.stamp().saturating_sub(self.lag.base) as usize;
        let waiting = &self.lag.waiting[from..];
        self.lag.work.fetch_add(waiting.len() as u64, Ordering::Relaxed);
        // Where the cell was before each shift, from the last one back.
        let mut places = vec![(row, column); waiting.len() + 1];
        for (index, shift) in waiting.iter().enumerate().rev() {
            places[index] = before(shift, places[index + 1]);
        }
        let mut tree = None;
        for (index, shift) in waiting.iter().enumerate() {
            // A formula whose cell stayed was rewritten when the shift was
            // made, if it needed to be.
            let (row, column) = places[index];
            if (if shift.axis == Axis::Rows { row } else { column }) < shift.shift.start() {
                continue;
            }
            let names = |id: NameId| {
                shift
                    .names
                    .iter()
                    .find(|(name, _)| *name == id)
                    .map(|(_, leads)| *leads)
            };
            let mut change = |reference: &FormulaRef| {
                shift_formula_reference(
                    &names,
                    reference,
                    Some(shift.block),
                    shift.block,
                    shift.data,
                    shift.axis,
                    shift.shift,
                    places[index],
                    places[index + 1],
                    None,
                )
            };
            let node = tree.as_ref().unwrap_or(formula.tree());
            match node.map_references(&mut change) {
                Ok(Some(node)) => tree = Some(node),
                Ok(None) => {}
                // Ruled out when the shift was made: it would have answered
                // `out_of_range` and changed nothing.
                Err(_) => debug_assert!(false, "a waiting shift pushes a reference past the edge"),
            }
        }
        Some(match tree {
            Some(node) => Formula::new(Shared::new(node)).stamped(version),
            None => formula.clone().stamped(version),
        })
    }

    /// A cell's record as it reads now: its formula through `current`.
    pub(crate) fn current_slot<'a>(&self, row: u32, column: u32, slot: &'a Slot) -> Cow<'a, Slot> {
        match &slot.input {
            Input::Formula(formula) => match self.caught_up(row, column, formula) {
                Some(formula) => Cow::Owned(Slot {
                    input: Input::Formula(formula),
                    ..slot.clone()
                }),
                None => Cow::Borrowed(slot),
            },
            _ => Cow::Borrowed(slot),
        }
    }

    /// The cell's record as it reads now.
    pub(crate) fn get_current(&self, row: u32, column: u32) -> Option<Cow<'_, Slot>> {
        self.get(row, column).map(|slot| self.current_slot(row, column, slot))
    }

    /// The filled cells as they read now, by column then row.
    pub(crate) fn cells_current(&self) -> impl Iterator<Item = ((u32, u32), Cow<'_, Slot>)> {
        self.cells()
            .map(|((row, column), slot)| ((row, column), self.current_slot(row, column, slot)))
    }

    /// Brings every formula up to date, in place, and keeps no shift.
    /// Answers the cells whose formula changed, with the formula now there.
    pub(crate) fn settle(&mut self) -> Vec<((u32, u32), Formula)> {
        let mut settled = Vec::new();
        if self.lag.len() > 0 {
            for ((row, column), slot) in self.cells() {
                if let Input::Formula(formula) = &slot.input
                    && let Some(formula) = self.caught_up(row, column, formula)
                {
                    settled.push(((row, column), formula));
                }
            }
        }
        self.lag.clear();
        for &((row, column), ref formula) in &settled {
            self.restamp(row, column, formula.clone());
        }
        settled
    }
}
