//! R42: inserting or deleting a Grid's rows or columns shifts its cells and
//! every stored reference that points into it.
//!
//! Every stored position moves through `LineShift::span`: named references
//! and comment anchors (`shift_reference`) and formula references
//! (`shift_formula_reference`), cells and ranges alike (R42, R55).

use std::collections::BTreeMap;

use crate::address::{Address, KeyId, Reference, Root, Step};
use crate::calc_shift::{Moves, moves};
use crate::document::{BlockId, DATA, Document};
use crate::error::EngineError;
use crate::formula::{CellRef, Coord, Extent, FormulaRef, Node, RangePart, RefStep, Target};
use crate::formulas::origin;
use crate::grid::{Grid, Removed};
use crate::grid_lag::{MAX_WAITING, Waiting, kept_for_undo};
use crate::limits::{GRID_COLUMNS, GRID_ROWS};
use crate::lines::{Axis, LineShift, Shifted, SpanShifted};
use crate::names::{NameId, Named, NamedItem};
use crate::value::Value;

/// Where a stored reference goes when lines of one Grid are inserted or
/// deleted (R42). The Grid is the `data` of `grid`, and `data` is that key's
/// interned id.
///
/// Answers `Ok(None)` when the reference doesn't move, `Ok(Some(..))` with the
/// moved reference, and `out_of_range` when the insert would push it past the
/// edge (R42). A reference into deleted lines is kept as it is and marked
/// deleted. A reference that reaches the Grid through a named item (a name for
/// the whole Grid, then a cell) moves too; a cell inside the named item's own
/// target moves when that named item does.
pub(crate) fn shift_reference(
    names: &BTreeMap<NameId, NamedItem>,
    reference: &Reference,
    grid: BlockId,
    data: KeyId,
    axis: Axis,
    shift: LineShift,
) -> Result<Option<Reference>, EngineError> {
    if reference.deleted {
        return Ok(None);
    }
    let Some(prefix) = grid_prefix(names, reference.target.root, grid) else {
        return Ok(None);
    };
    let own = &reference.target.path;
    let step = |at: usize| prefix.get(at).or_else(|| own.get(at - prefix.len())).copied();
    if step(0) != Some(Step::Key(data)) || prefix.len() > 1 {
        return Ok(None);
    }
    let limit = axis.limit();
    match (step(1), &reference.range) {
        (Some(Step::Cell(row, column)), _) => {
            let line = if axis == Axis::Rows { row } else { column };
            let moved = match shift.span(line, line, limit) {
                SpanShifted::To(to, _) if to == line => return Ok(None),
                SpanShifted::To(to, _) if axis == Axis::Rows => Step::Cell(to, column),
                SpanShifted::To(to, _) => Step::Cell(row, to),
                SpanShifted::Deleted => return Ok(Some(deleted(reference))),
                SpanShifted::PastEdge => return Err(EngineError::OutOfRange),
            };
            let mut target = reference.target.clone();
            target.path[1 - prefix.len()] = moved;
            Ok(Some(Reference {
                target,
                range: reference.range.clone(),
                deleted: false,
            }))
        }
        // A named range over the Grid's cells: its positions are fixed.
        (None, Some(RangePart::Cells { rows, columns })) => {
            let extent = if axis == Axis::Rows { *rows } else { *columns };
            let mut flag = false;
            let moved = shift_extent(extent, 0, 0, limit, Some(shift), &mut flag, false)?;
            if flag {
                return Ok(Some(deleted(reference)));
            }
            if moved == extent {
                return Ok(None);
            }
            let range = if axis == Axis::Rows {
                RangePart::Cells {
                    rows: moved,
                    columns: *columns,
                }
            } else {
                RangePart::Cells {
                    rows: *rows,
                    columns: moved,
                }
            };
            Ok(Some(Reference {
                target: reference.target.clone(),
                range: Some(range),
                deleted: false,
            }))
        }
        _ => Ok(None),
    }
}

fn deleted(reference: &Reference) -> Reference {
    let mut kept = reference.clone();
    kept.deleted = true;
    kept
}

/// The steps the named items in front of a reference add, innermost first,
/// as `reach` follows them, when the reference reaches the block `grid`.
/// `None` when it reaches another block, or no block (R42, R50).
fn grid_prefix(names: &BTreeMap<NameId, NamedItem>, root: Root, grid: BlockId) -> Option<Vec<Step>> {
    let mut root = root;
    let mut prefixes: Vec<&[Step]> = Vec::new();
    while let Root::Name(id) = root {
        let Some(NamedItem {
            content: Named::Reference(through),
            ..
        }) = names.get(&id)
        else {
            return None;
        };
        // A deleted, looping or range name reaches no cell (R42, R50).
        if through.deleted || through.range.is_some() || prefixes.len() >= names.len() {
            return None;
        }
        prefixes.push(&through.target.path);
        root = through.target.root;
    }
    if root != Root::Block(grid) {
        return None;
    }
    Some(prefixes.iter().rev().flat_map(|path| path.iter().copied()).collect())
}

/// Where a named item leads, seen from a line shift of one block's Grid: to
/// the block, or to its Grid. A shift waiting in a Grid (`grid_lag.rs`)
/// keeps what the names led to when it was made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Leads {
    Block,
    Grid,
}

/// Where the named item `id` leads, for a line shift of `grid`'s Grid.
pub(crate) fn leads(names: &BTreeMap<NameId, NamedItem>, id: NameId, grid: BlockId, data: KeyId) -> Option<Leads> {
    match grid_prefix(names, Root::Name(id), grid)?.as_slice() {
        [] => Some(Leads::Block),
        [Step::Key(key)] if *key == data => Some(Leads::Grid),
        _ => None,
    }
}

/// True when every position in a range is fixed, as a named range's must be
/// (R50).
pub(crate) fn fixed(range: &RangePart) -> bool {
    let fixed_extent = |extent: &Extent| match extent {
        Extent::Whole => true,
        Extent::Lines(a, b) => matches!((a, b), (Coord::Absolute(_), Coord::Absolute(_))),
    };
    match range {
        RangePart::Cells { rows, columns } => fixed_extent(rows) && fixed_extent(columns),
        _ => true,
    }
}

/// True when a stored range's first position comes before or at its last
/// on every axis. A reversed one (rows 9 to 2) is refused with
/// `invalid_reference` (gate 7).
pub(crate) fn ordered(range: &RangePart) -> bool {
    let lines = |extent: &Extent| match extent {
        Extent::Lines(Coord::Absolute(a), Coord::Absolute(b)) => a <= b,
        _ => true,
    };
    let bracket = |bracket: &crate::formula::Bracket| match bracket {
        crate::formula::Bracket::Span(a, b) => a <= b,
        crate::formula::Bracket::One(_) => true,
    };
    match range {
        RangePart::Cells { rows, columns } => lines(rows) && lines(columns),
        RangePart::Items(a, b) => a <= b,
        RangePart::Elements(rows, columns) => bracket(rows) && bracket(columns),
        RangePart::Rows(_, Some((a, b))) | RangePart::Fields(_, _, Some((a, b))) | RangePart::List(_, Some((a, b))) => {
            a <= b
        }
        RangePart::Rows(_, None) | RangePart::Fields(_, _, None) | RangePart::List(_, None) | RangePart::Spill => true,
    }
}

/// Where one range's lines go on one axis (R42). `old` and `new` are the
/// formula's origin on this axis before and after the change; `shift` is set
/// when the range is in the shifted Grid on this axis. A range all of whose
/// lines are deleted sets `deleted` and keeps its lines where they were.
/// With `keep`, relative parts stay as they are and only absolute ones move
/// (a whole line's validation across the line, R152).
fn shift_extent(
    extent: Extent,
    old: u32,
    new: u32,
    limit: u32,
    shift: Option<LineShift>,
    deleted: &mut bool,
    keep: bool,
) -> Result<Extent, EngineError> {
    let Extent::Lines(a, b) = extent else {
        return Ok(extent);
    };
    if keep {
        let mut end = |coord: Coord| -> Result<Coord, EngineError> {
            let Coord::Absolute(at) = coord else { return Ok(coord) };
            match shift.map(|shift| shift.span(at, at, limit)) {
                Some(SpanShifted::To(to, _)) => Ok(Coord::Absolute(to)),
                Some(SpanShifted::Deleted) => {
                    *deleted = true;
                    Ok(coord)
                }
                Some(SpanShifted::PastEdge) => Err(EngineError::OutOfRange),
                None => Ok(coord),
            }
        };
        return Ok(Extent::Lines(end(a)?, end(b)?));
    }
    let (Some(first), Some(last)) = (a.resolve(old, limit), b.resolve(old, limit)) else {
        // Already off the grid: written `#REF!`, left as it is.
        return Ok(extent);
    };
    let (first, last) = match shift.map(|shift| shift.span(first, last, limit)) {
        None => (first, last),
        Some(SpanShifted::To(first, last)) => (first, last),
        Some(SpanShifted::Deleted) => {
            *deleted = true;
            (first, last)
        }
        Some(SpanShifted::PastEdge) => return Err(EngineError::OutOfRange),
    };
    Ok(Extent::Lines(a.at(first, new), b.at(last, new)))
}

/// R42, R55: where one formula reference goes when lines of the Grid of
/// `grid` are inserted or deleted, for a formula in a slot of block `own`
/// whose origin moves from `old` to `new`. Every grid position goes
/// through `LineShift::span`, like named references and comment anchors.
/// Relative parts are measured again from the new origin, so a reference to a
/// cell that didn't move still points at it. A reference all of whose lines
/// are deleted is marked deleted and kept. Answers `None` when
/// nothing changes.
#[allow(clippy::too_many_arguments)]
pub(crate) fn shift_formula_reference(
    names: &dyn Fn(NameId) -> Option<Leads>,
    reference: &FormulaRef,
    own: Option<BlockId>,
    grid: BlockId,
    data: KeyId,
    axis: Axis,
    shift: LineShift,
    old: (u32, u32),
    new: (u32, u32),
    keep: Option<Axis>,
) -> Result<Option<FormulaRef>, EngineError> {
    let keep_rows = keep == Some(Axis::Rows);
    let keep_columns = keep == Some(Axis::Columns);
    // Where in the path the shifted Grid's cells start, if it reaches them.
    let start = match &reference.target {
        Target::Own => (own == Some(grid)).then_some(0),
        Target::Block(id) => (*id == grid && reference.path.first() == Some(&RefStep::Key(data))).then_some(1),
        Target::Name(id) => match names(*id) {
            Some(Leads::Block) => (reference.path.first() == Some(&RefStep::Key(data))).then_some(1),
            Some(Leads::Grid) => Some(0),
            None => None,
        },
        Target::This => (own == Some(grid) && reference.path.first() == Some(&RefStep::Key(data))).then_some(1),
        Target::Unresolved(_) => None,
    };
    let start = if reference.deleted { None } else { start };
    let mut moved = reference.clone();
    let mut deleted = false;
    let rows_shift = |into: bool| (into && axis == Axis::Rows).then_some(shift);
    let columns_shift = |into: bool| (into && axis == Axis::Columns).then_some(shift);
    let length = moved.path.len();
    for (index, step) in moved.path.iter_mut().enumerate() {
        if let RefStep::Cell(cell) = step {
            let into = start == Some(index);
            let rows = shift_extent(
                Extent::Lines(cell.row, cell.row),
                old.0,
                new.0,
                GRID_ROWS,
                rows_shift(into),
                &mut deleted,
                keep_rows,
            )?;
            let columns = shift_extent(
                Extent::Lines(cell.column, cell.column),
                old.1,
                new.1,
                GRID_COLUMNS,
                columns_shift(into),
                &mut deleted,
                keep_columns,
            )?;
            if let (Extent::Lines(row, _), Extent::Lines(column, _)) = (rows, columns) {
                *cell = CellRef { row, column };
            }
        }
    }
    if let Some(RangePart::Cells { rows, columns }) = &mut moved.range {
        let into = start == Some(length);
        *rows = shift_extent(
            *rows,
            old.0,
            new.0,
            GRID_ROWS,
            rows_shift(into),
            &mut deleted,
            keep_rows,
        )?;
        *columns = shift_extent(
            *columns,
            old.1,
            new.1,
            GRID_COLUMNS,
            columns_shift(into),
            &mut deleted,
            keep_columns,
        )?;
    }
    if deleted {
        // Kept where it pointed, measured from the new origin, and marked.
        moved = reference.clone();
        for step in &mut moved.path {
            if let RefStep::Cell(cell) = step {
                let mut ignore = false;
                if let (Ok(Extent::Lines(row, _)), Ok(Extent::Lines(column, _))) = (
                    shift_extent(
                        Extent::Lines(cell.row, cell.row),
                        old.0,
                        new.0,
                        GRID_ROWS,
                        None,
                        &mut ignore,
                        keep_rows,
                    ),
                    shift_extent(
                        Extent::Lines(cell.column, cell.column),
                        old.1,
                        new.1,
                        GRID_COLUMNS,
                        None,
                        &mut ignore,
                        keep_columns,
                    ),
                ) {
                    *cell = CellRef { row, column };
                }
            }
        }
        if let Some(RangePart::Cells { rows, columns }) = &mut moved.range {
            let mut ignore = false;
            *rows = shift_extent(*rows, old.0, new.0, GRID_ROWS, None, &mut ignore, keep_rows)?;
            *columns = shift_extent(*columns, old.1, new.1, GRID_COLUMNS, None, &mut ignore, keep_columns)?;
        }
        moved.deleted = true;
    }
    Ok((moved != *reference).then_some(moved))
}

/// Changes, crate-only: the outside world goes through `Document::apply` (step 8).
impl Document {
    /// R42: inserts or deletes rows or columns of a block's Grid, and shifts
    /// every stored reference into it: named items' and comment anchors'
    /// (R67). A block without `data` answers
    /// `missing_property`, and `data` that isn't a Grid `invalid_reference`
    /// (R41). An insert that would push a cell, a style, a size or a reference
    /// past the edge answers `out_of_range` and changes nothing. Hands
    /// back what a delete took out.
    pub(crate) fn shift_lines(&mut self, block: BlockId, axis: Axis, shift: LineShift) -> Result<Removed, EngineError> {
        #[cfg(test)]
        if self.eager_lines {
            return self.eager_shift_lines(block, axis, shift);
        }
        let grid = self.grid(block)?;
        grid.check_shift(axis, shift)?;
        // R152: validation rules follow, before anything moves.
        let split = self.shift_rules(block, axis, shift)?;
        let data = self.keys.intern(DATA);
        let grid_at = Address::block(block).then(Step::Key(data));
        // Lines moving move slots: the graph moves in place, and what the
        // change affects is marked (`calc_shift.rs`).
        let shifting = self.begin_shift(block, axis, shift);
        // The formulas that move with their cells keep their trees: the shift
        // waits for them (`grid_lag.rs`). The rest are rewritten now.
        let (now, checked, lost) = match &shifting {
            Some(s) => {
                let edge = match shift {
                    LineShift::Insert { count, .. } => self.calc.graph.readers_at_edge(
                        crate::graph::shift::Move {
                            grid: &grid_at,
                            axis,
                            shift,
                        },
                        count,
                    ),
                    LineShift::Delete { .. } => Vec::new(),
                };
                let grid = self.grid(block)?;
                let split = s.split(axis, shift, &edge, &mut |at| kept_for_undo(grid, at));
                (split.now, split.checked, split.lost)
            }
            None => {
                // No graph: every formula is looked at.
                let (mut now, mut moving) = (Vec::new(), Vec::new());
                for (index, at) in self.formula_slots().into_iter().enumerate() {
                    match moves(&grid_at, &at, axis, shift) {
                        Moves::No => now.push((index, at)),
                        Moves::Yes => moving.push(at),
                        Moves::Deleted => {}
                    }
                }
                (now, moving.clone(), moving)
            }
        };
        self.invalidate();
        let mut moved = Vec::new();
        let mut anchors = Vec::new();
        // R55: every formula reference into the Grid, and every formula in it.
        let places: Vec<usize> = now.iter().map(|(index, _)| *index).collect();
        let formulas = self.shift_formulas(block, axis, shift, Some(now.into_iter().map(|(_, at)| at).collect()))?;
        // R239: a calculated field with no rows has no cell in the graph.
        let rowless = self.rowless_fields();
        let rowless = self.shift_formulas(block, axis, shift, Some(rowless))?;
        // Those that wait are only checked: an insert must not push one past
        // the edge. What a delete makes of one that reads deleted lines
        // is kept as it was, for undo.
        self.shift_formulas(block, axis, shift, Some(checked))?;
        let mut kept = Vec::new();
        let deleting = matches!(shift, LineShift::Delete { .. });
        // Those with a reference off the grid, which the move may bring back.
        let mut off_grid = Vec::new();
        for at in lost {
            // Without a graph every formula that moves is here, and nothing
            // says which read deleted lines: a delete keeps them all.
            if shifting.is_none() && !deleting && !self.grid(block).is_ok_and(|grid| kept_for_undo(grid, &at)) {
                continue;
            }
            if let (Some(formula), [_, Step::Cell(row, column)]) = (self.formula_at(&at), &at.path[..]) {
                if self.grid(block).is_ok_and(|grid| kept_for_undo(grid, &at)) {
                    off_grid.push((*row, *column));
                }
                kept.push(((*row, *column), formula.detached()));
            }
        }
        for (&id, item) in &self.names {
            if let Named::Reference(reference) = &item.content
                && let Some(new) = shift_reference(&self.names, reference, block, data, axis, shift)?
            {
                moved.push((id, new));
            }
        }
        // R67: comment anchors move like named references.
        for (&id, comment) in &self.comments {
            if let Some(new) = shift_reference(&self.names, &comment.anchor, block, data, axis, shift)? {
                anchors.push((id, new));
            }
        }
        let mut rewritten = Vec::with_capacity(formulas.len());
        for (index, at, node) in formulas {
            let formula = self.intern(node);
            rewritten.push((places[index], formula.clone()));
            self.replace_formula(&at, formula)?;
        }
        for (_, at, node) in rowless {
            let formula = self.intern(node);
            self.replace_formula(&at, formula)?;
        }
        let waiting = self.waiting_shift(block, data, axis, shift);
        let mut removed = self.with_grid(block, |grid| grid.shift(axis, shift, Some(waiting)))?;
        self.lagging = true;
        removed.formulas = kept;
        self.journal_lines(block, axis, shift, &removed);
        for (id, new) in moved {
            self.tracked_named(id, |doc| {
                if let Some(item) = doc.names.get_mut(&id) {
                    item.content = Named::Reference(new);
                }
                Ok(())
            })?;
        }
        for (id, new) in anchors {
            self.tracked_comment(id, |doc| {
                if let Some(comment) = doc.comments.get_mut(&id) {
                    comment.anchor = new;
                }
                Ok(())
            })?;
        }
        match shifting {
            Some(shifting) => {
                self.end_shift(axis, shift, shifting, rewritten);
                self.file_again(block, axis, shift, &off_grid);
            }
            None => self.shift_calc(block, axis, shift),
        }
        if self.grid(block).is_ok_and(|grid| grid.waiting() >= MAX_WAITING) {
            self.settle_grid(block);
        }
        self.recheck_across(axis);
        self.place_rules(split)?;
        Ok(removed)
    }

    /// The shift a Grid's moving formulas wait for: what rewriting them now
    /// would use (`grid_lag.rs`).
    pub(crate) fn waiting_shift(&self, block: BlockId, data: KeyId, axis: Axis, shift: LineShift) -> Waiting {
        let names = self
            .names
            .keys()
            .filter_map(|&id| leads(&self.names, id, block, data).map(|leads| (id, leads)))
            .collect();
        Waiting {
            block,
            data,
            axis,
            shift,
            names,
        }
    }

    /// The new tree of every formula that a line change of `block`'s Grid
    /// changes, by the formula's address before the change. Formulas in deleted
    /// lines are left out: they go with their cells. Nothing changes here, so an
    /// insert that pushes a reference past the edge changes nothing.
    /// `only` names the formulas that can change, when the graph knows them;
    /// otherwise every formula is looked at. Each changed one comes with its
    /// place in that list.
    pub(crate) fn shift_formulas(
        &mut self,
        block: BlockId,
        axis: Axis,
        shift: LineShift,
        only: Option<Vec<Address>>,
    ) -> Result<Vec<(usize, Address, Node)>, EngineError> {
        let slots = only.unwrap_or_else(|| self.formula_slots());
        let data = self.keys.intern(DATA);
        let mut changed = Vec::new();
        for (index, at) in slots.into_iter().enumerate() {
            let Some(formula) = self.formula_to_rewrite(&at) else {
                continue;
            };
            let old = origin(&at);
            let mut new = old;
            if at.root == Root::Block(block)
                && let [Step::Key(key), Step::Cell(row, column)] = at.path[..]
                && key == data
            {
                let line = if axis == Axis::Rows { row } else { column };
                match shift.position(line, axis.limit()) {
                    Shifted::To(to) if axis == Axis::Rows => new = (to, column),
                    Shifted::To(to) => new = (row, to),
                    Shifted::Deleted => continue,
                    Shifted::PastEdge => return Err(EngineError::OutOfRange),
                }
            }
            let own = match at.root {
                Root::Block(id) => Some(id),
                Root::Name(_) => None,
            };
            let names = |id| leads(&self.names, id, block, data);
            let mut change = |reference: &FormulaRef| {
                shift_formula_reference(&names, reference, own, block, data, axis, shift, old, new, None)
            };
            if let Some(node) = formula.tree().map_references(&mut change)? {
                changed.push((index, at, node));
            }
        }
        Ok(changed)
    }

    /// The block's Grid (R21).
    pub(crate) fn grid(&self, block: BlockId) -> Result<&Grid, EngineError> {
        let slot = self
            .block(block)
            .ok_or(EngineError::MissingBlock)?
            .get(DATA)
            .ok_or(EngineError::MissingProperty)?;
        match slot.value() {
            Some(Value::Grid(grid)) => Ok(grid),
            _ => Err(EngineError::InvalidReference),
        }
    }
}
