//! R42: the document's side of `grid_lag.rs`: reading a stored formula as
//! it is now, and bringing a Grid's formulas up to date (settling) when
//! waiting would cost more than it saves, or before the Grid is replaced.

use crate::address::{Address, Root, Step};
use crate::document::{BlockId, DATA, Document};
use crate::formula::Formula;
use crate::graph::{Dependent, Source};
use crate::grid::Grid;
use crate::lines::{Axis, LineShift};

/// Reading and settling, for the document.
impl Document {
    /// A stored formula as it reads now (R42): `formula`, found in the slot at
    /// `at`, with every line shift it hasn't had. Every read of a stored
    /// formula goes through here (or through `Grid::current` for a Grid's own
    /// cells).
    pub(crate) fn current(&self, at: &Address, formula: &Formula) -> Formula {
        match self.lagging_cell(at) {
            Some((grid, row, column)) => grid.current(row, column, formula),
            None => formula.clone(),
        }
    }

    /// The stamp of a formula in the cell at `at` that has every shift its
    /// Grid has had; `None` when `at` isn't a cell of a block's Grid.
    pub(crate) fn shifts_so_far(&self, at: &Address) -> Option<u32> {
        let Root::Block(block) = at.root else { return None };
        let [Step::Key(key), Step::Cell(..)] = at.path[..] else {
            return None;
        };
        if Some(key) != self.keys.id(DATA) {
            return None;
        }
        Some(self.grid(block).ok()?.version())
    }

    /// The block Grid that `at` is a cell of, when it has shifts waiting.
    fn lagging_cell(&self, at: &Address) -> Option<(&Grid, u32, u32)> {
        if !self.lagging {
            debug_assert!(self.settled(), "a Grid with shifts waiting, and the document says none");
            return None;
        }
        let Root::Block(block) = at.root else { return None };
        let [Step::Key(key), Step::Cell(row, column)] = at.path[..] else {
            return None;
        };
        if Some(key) != self.keys.id(DATA) {
            return None;
        }
        let grid = self.grid(block).ok()?;
        (grid.waiting() > 0).then_some((grid, row, column))
    }

    /// Brings every formula of the block's Grid up to date, and its source in
    /// the graph, and keeps no shift waiting (after `MAX_WAITING`, or before
    /// the Grid is replaced or taken out). Nothing a user sees changes, so it
    /// is never recorded.
    pub(crate) fn settle_grid(&mut self, block: BlockId) {
        if !self.grid(block).is_ok_and(|grid| grid.waiting() > 0) {
            return;
        }
        let Ok(settled) = self.with_grid(block, |grid| Ok(grid.settle())) else {
            return;
        };
        let Some(data) = self.keys.id(DATA) else { return };
        if !self.calc.built {
            return;
        }
        let grid = Address::block(block).then(Step::Key(data));
        for ((row, column), formula) in settled {
            let who = Dependent::Formula(grid.clone().then(Step::Cell(row, column)));
            if let Some(id) = self.calc.graph.id(&who) {
                self.calc.graph.set_source(id, Source::Formula(formula));
            }
        }
    }

    /// After a line shift of the block's Grid: the formulas at `cells` (where
    /// they were before it) are filed again where they are now. A reference
    /// off the grid that the move brought back onto it reads cells now
    /// and nothing in the graph says so.
    pub(crate) fn file_again(&mut self, block: BlockId, axis: Axis, shift: LineShift, cells: &[(u32, u32)]) {
        let Some(data) = self.keys.id(DATA) else { return };
        let grid = Address::block(block).then(Step::Key(data));
        let mv = crate::graph::shift::Move {
            grid: &grid,
            axis,
            shift,
        };
        let moved: Vec<Address> = cells
            .iter()
            .filter_map(|&(row, column)| mv.cell(row, column))
            .map(|(row, column)| grid.clone().then(Step::Cell(row, column)))
            .collect();
        for at in moved {
            self.edited(&at);
        }
    }

    /// Before a recalculation: the Grids whose reads have cost as much as
    /// rewriting them settle (`Grid::busy`), and with `all` (everything is
    /// about to be read, R80) every Grid with shifts waiting does.
    pub(crate) fn settle_busy(&mut self, all: bool) {
        if !self.lagging {
            return;
        }
        let blocks: Vec<BlockId> = self
            .blocks
            .keys()
            .copied()
            .filter(|&block| {
                self.grid(block)
                    .is_ok_and(|grid| grid.waiting() > 0 && (all || grid.busy()))
            })
            .collect();
        for block in blocks {
            self.settle_grid(block);
        }
        self.lagging = !self.settled();
    }

    /// Whether no block Grid has shifts waiting.
    fn settled(&self) -> bool {
        self.blocks
            .keys()
            .all(|&block| self.grid(block).map_or(true, |grid| grid.waiting() == 0))
    }

    /// Before the slot at `at` is replaced or taken out: a block Grid it is,
    /// or holds, settles first, so nothing that kept one of its formulas
    /// (the graph) is left with shifts it can't have any more.
    pub(crate) fn settle_under(&mut self, at: &Address) {
        let Root::Block(block) = at.root else { return };
        let holds = match at.path[..] {
            [] => true,
            [Step::Key(key)] => Some(key) == self.keys.id(DATA),
            _ => false,
        };
        if holds {
            self.settle_grid(block);
        }
    }
}
