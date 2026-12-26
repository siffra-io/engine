//! R42, R80, R82, R135: what a line insert or delete does to what is
//! calculated, when the graph is built.
//!
//! Only the Grid's own block is visited, and the readers of it that the
//! block graph names (`graph/shift.rs`): no other block is. The graph is
//! shifted in place, results, validation answers, spills and volatile flags
//! move with their cells, and only what the change can affect is marked. A
//! reference that moves with what it reads still reads the same values, so
//! the readers marked are those of the lines at the change: a range an
//! insert lands inside, or one a delete cuts into, whole columns or rows,
//! the whole Grid, spills drawn there, and moved validation checks (they
//! read from their own slot). Spilled cells aren't stored, so they don't
//! move with the lines: the readers of a spill over the changed lines, before
//! and after, and of a spill that leaves with its formula's cell, are marked
//! too. An error result names the cell it started at
//! (R89): its addresses move too, along the readers that hold it.

use std::collections::{HashMap, HashSet};

use crate::address::{Address, Step};
use crate::calc::Spill;
use crate::document::{BlockId, DATA, Document};
use crate::formula::Formula;
use crate::graph::shift::{Move, Plan};
use crate::graph::{Dependent, Filing, Id, Rect, Source};
use crate::limits::{GRID_COLUMNS, GRID_ROWS};
use crate::lines::{Axis, LineShift, Shifted, SpanShifted};
use crate::shared::Shared;
use crate::value::{Value, reasons};

/// The lines at a change whose spills are looked at again: on both sides of
/// an insert, or the deleted ones.
fn changed_lines(axis: Axis, shift: LineShift) -> Rect {
    let (first, last) = match shift {
        LineShift::Insert { at, .. } => (at.saturating_sub(1), at),
        LineShift::Delete { at, count } => (at, at + count.max(1) - 1),
    };
    match axis {
        Axis::Rows => Rect {
            rows: (first, last),
            columns: (0, GRID_COLUMNS - 1),
        },
        Axis::Columns => Rect {
            rows: (0, GRID_ROWS - 1),
            columns: (first, last),
        },
    }
}

/// A spill that didn't move with its Grid's lines: the formula's cell now,
/// when it is still there, and the cells it covered, where they are now.
struct LostSpill {
    formula: Option<Address>,
    area: Option<Rect>,
}

/// Where a spill's cells are after the lines moved, the part still there.
fn shifted_area(mv: Move<'_>, area: &Rect) -> Option<Rect> {
    let limit = mv.axis.limit();
    let (first, last) = match mv.axis {
        Axis::Rows => area.rows,
        Axis::Columns => area.columns,
    };
    let lines = match mv.shift.span(first, last, limit) {
        SpanShifted::To(a, b) => (a, b),
        SpanShifted::Deleted => return None,
        SpanShifted::PastEdge => match mv.shift.position(first, limit) {
            Shifted::To(a) => (a, limit - 1),
            _ => return None,
        },
    };
    Some(match mv.axis {
        Axis::Rows => Rect {
            rows: lines,
            columns: area.columns,
        },
        Axis::Columns => Rect {
            rows: area.rows,
            columns: lines,
        },
    })
}

/// Address lists already moved, by the list they were moved from: the cells
/// of one cycle are shared by all its errors. `None` when a list names a
/// deleted cell.
type MovedLists = HashMap<usize, (Shared<[Address]>, Option<Shared<[Address]>>)>;

/// What a line change does to a result that names places: an error names
/// the cell it started at and the cells of its cycle (R89), and those move
/// with their cells. `Err(())` when one is in deleted lines, or the result
/// holds other values that may name places (a container): it is
/// recalculated instead.
fn move_places(
    value: &Value,
    moved: &dyn Fn(&Address) -> Option<Address>,
    lists: &mut MovedLists,
) -> Result<Option<Value>, ()> {
    match value {
        Value::Empty | Value::Literal(_) => Ok(None),
        // Its text names the cell the reference reads, as written.
        Value::Error(error) if error.reason.as_ref().is_some_and(|r| &*r.code == reasons::NOT_A_SPILL) => Err(()),
        Value::Error(error) => {
            let origin = match &error.origin {
                Some(at) => Some(moved(at).ok_or(())?),
                None => None,
            };
            // A cycle's members share one list: it is moved once. The old
            // list is held while the map lives, so its key can't be reused.
            let key = Shared::as_ptr(&error.addresses).cast::<u8>() as usize;
            let addresses = lists
                .entry(key)
                .or_insert_with(|| {
                    let list = error.addresses.iter().map(moved).collect::<Option<Vec<_>>>();
                    let list = list.map(|list| {
                        if *list == *error.addresses {
                            error.addresses.clone()
                        } else {
                            list.into()
                        }
                    });
                    (error.addresses.clone(), list)
                })
                .1
                .clone()
                .ok_or(())?;
            if origin == error.origin && Shared::ptr_eq(&addresses, &error.addresses) {
                return Ok(None);
            }
            Ok(Some(Value::Error(Shared::new(crate::value::ErrorValue {
                kind: error.kind,
                origin,
                addresses,
                reason: error.reason.clone(),
            }))))
        }
        _ => Err(()),
    }
}

/// A line change under way: what it touches, found before anything moved.
pub(crate) struct Shifting {
    grid: Address,
    plan: Plan,
    /// What each plain reader the graph takes out read before.
    plain: Vec<(Id, Vec<Filing>)>,
    /// The checks taken out, where they were.
    checks: Vec<Address>,
    /// Which of the candidates move themselves.
    moved: Vec<usize>,
    /// The formulas whose references may say something else after the
    /// change: those that move, and those that read what moves.
    candidates: Vec<(Id, Address)>,
    /// Spills drawn or blocked over the changed lines, where they were.
    spills: Vec<Address>,
    /// The readers of those spills' cells before the change:
    /// spilled cells aren't stored, so they don't move with the lines a
    /// reader's range moves with.
    spill_readers: Vec<Id>,
}

impl Shifting {
    /// The formulas whose references may say something else, where they
    /// are before the change (the eager rewrite in `tests/lazy_fuzz.rs`).
    #[cfg(test)]
    pub(crate) fn candidates(&self) -> Vec<Address> {
        self.candidates.iter().map(|(_, at)| at.clone()).collect()
    }

    /// The candidates split as `grid_lag.rs` wants them, each with its
    /// place among the candidates: those rewritten now (everything that
    /// doesn't move with its cell), those that move with their cell and are
    /// only checked (an insert could push them past the edge: `edge`), and
    /// those that move and that the opposite shift wouldn't bring back: they
    /// read deleted lines, or `kept` says so (kept as they were, for undo).
    pub(crate) fn split(
        &self,
        axis: Axis,
        shift: LineShift,
        edge: &[Id],
        kept: &mut dyn FnMut(&Address) -> bool,
    ) -> Split {
        let mut split = Split::default();
        let band: HashSet<Id> = self.plan.band.iter().copied().collect();
        let edge: HashSet<Id> = edge.iter().copied().collect();
        for (index, (id, at)) in self.candidates.iter().enumerate() {
            match moves(&self.grid, at, axis, shift) {
                Moves::No => split.now.push((index, at.clone())),
                Moves::Deleted => {}
                Moves::Yes => {
                    if edge.contains(id) {
                        split.checked.push(at.clone());
                    }
                    if kept(at) || (band.contains(id) && matches!(shift, LineShift::Delete { .. })) {
                        split.lost.push(at.clone());
                    }
                }
            }
        }
        split
    }
}

/// `Shifting::split`.
#[derive(Default)]
pub(crate) struct Split {
    pub(crate) now: Vec<(usize, Address)>,
    pub(crate) checked: Vec<Address>,
    pub(crate) lost: Vec<Address>,
}

/// What a line change does to a formula's own slot.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Moves {
    /// It isn't a cell of the Grid, or its line stays: rewritten now.
    No,
    /// A cell of the Grid that moves: its shift waits (`grid_lag.rs`).
    Yes,
    /// A cell of the Grid in deleted lines: it goes with the cell.
    Deleted,
}

/// What a line change of `grid` does to the formula slot at `at`.
pub(crate) fn moves(grid: &Address, at: &Address, axis: Axis, shift: LineShift) -> Moves {
    let [Step::Cell(row, column)] = at.path.get(grid.path.len()..).unwrap_or_default() else {
        return Moves::No;
    };
    if at.root != grid.root || !at.path.starts_with(&grid.path) {
        return Moves::No;
    }
    let line = if axis == Axis::Rows { *row } else { *column };
    if line < shift.start() {
        return Moves::No;
    }
    match shift.position(line, axis.limit()) {
        crate::lines::Shifted::Deleted => Moves::Deleted,
        _ => Moves::Yes,
    }
}

impl Document {
    fn grid_address(&self, block: BlockId) -> Option<Address> {
        let data = self.keys.id(DATA)?;
        Some(Address::block(block).then(Step::Key(data)))
    }

    /// Before lines of `block`'s Grid move, with the graph built: what the
    /// change touches. The checks among it leave the graph; they are filed
    /// again where they go (`end_shift`). `None` when the graph isn't built.
    pub(crate) fn begin_shift(&mut self, block: BlockId, axis: Axis, shift: LineShift) -> Option<Shifting> {
        if !self.calc.built {
            return None;
        }
        let grid = self.grid_address(block)?;
        let mv = Move {
            grid: &grid,
            axis,
            shift,
        };
        let plan = self.calc.graph.plan(mv);
        let graph = &self.calc.graph;
        let mut checks = Vec::new();
        let mut plain = Vec::new();
        let mut moved = Vec::new();
        let mut taken = HashSet::new();
        for &id in plan.band.iter().chain(&plan.moved) {
            if !taken.insert(id) {
                continue;
            }
            match graph.who(id) {
                Some(Dependent::Check(at)) => checks.push((id, at.clone())),
                Some(Dependent::Formula(at)) if !graph.grouped(id) => {
                    let deleted = matches!(mv.address(at), Some(None));
                    if deleted || plan.band.binary_search(&id).is_ok() {
                        plain.push((id, self.filings_of(id)));
                    }
                }
                _ => {}
            }
        }
        let mut ids: Vec<Id> = plan.moved.iter().chain(&plan.below).copied().collect();
        ids.sort_unstable();
        ids.dedup();
        let candidates: Vec<(Id, Address)> = ids
            .into_iter()
            .filter_map(|id| match graph.who(id) {
                Some(Dependent::Formula(at)) => Some((id, at.clone())),
                _ => None,
            })
            .collect();
        for (index, (_, at)) in candidates.iter().enumerate() {
            if mv.address(at).is_some() {
                moved.push(index);
            }
        }
        let area = changed_lines(axis, shift);
        let mut spills = Vec::new();
        let mut spill_readers = Vec::new();
        for (&(row, column), spill) in self.calc.spills.get(&grid).into_iter().flatten() {
            if spill.area.meets(&area) {
                spills.push(grid.clone().then(Step::Cell(row, column)));
                if spill.placed {
                    self.calc
                        .graph
                        .dependents_in_area(&grid, &spill.area, &mut spill_readers);
                }
            }
        }
        let mut kept = Vec::new();
        for (id, at) in checks {
            let filings = self.filings_of(id);
            self.calc.marks.forget(id);
            self.calc.graph.unfile(id, &filings);
            kept.push(at);
        }
        Some(Shifting {
            grid,
            plan,
            plain,
            checks: kept,
            moved,
            candidates,
            spills,
            spill_readers,
        })
    }

    /// After lines of `block`'s Grid moved: shifts the graph and what is
    /// kept of the last recalculation, and marks what the change affects.
    /// `rewritten` holds the formulas written again, by their place in the
    /// candidates.
    pub(crate) fn end_shift(&mut self, axis: Axis, shift: LineShift, s: Shifting, rewritten: Vec<(usize, Formula)>) {
        let grid = s.grid.clone();
        let mv = Move {
            grid: &grid,
            axis,
            shift,
        };
        let to = |at: &Address| match mv.address(at) {
            None => Some(at.clone()),
            Some(to) => to,
        };
        let left = self.calc.graph.shift(mv, &s.plan, s.plain);
        for id in left {
            for member in self.calc.marks.forget(id) {
                self.calc.marks.fresh.push(member);
                self.calc.marks.mark(member);
            }
        }
        for (index, formula) in rewritten {
            if let Some((id, at)) = s.candidates.get(index) {
                // It has every shift so far, whatever its slot still says (a
                // replay writes the slot later), and later ones reach it.
                let stamp = to(at).and_then(|at| self.shifts_so_far(&at));
                let formula = match stamp {
                    Some(stamp) => formula.stamped(stamp),
                    None => formula,
                };
                self.calc.graph.set_source(*id, Source::Formula(formula));
            }
        }
        // Results and flags of the formulas that moved, and of the checks.
        let mut results = Vec::new();
        for &index in &s.moved {
            let at = &s.candidates[index].1;
            results.extend(self.calc.results.remove(at).map(|r| (index, r)));
        }
        for (index, result) in results {
            if let Some(Some(at)) = mv.address(&s.candidates[index].1) {
                self.calc.results.insert(at, result);
            }
        }
        let mut answers = Vec::new();
        for at in &s.checks {
            answers.extend(self.calc.checks.remove(at).map(|r| (at.clone(), r)));
        }
        for (at, answer) in answers {
            if let Some(Some(at)) = mv.address(&at) {
                self.calc.checks.insert(at, answer);
            }
        }
        // Every flag leaves before one is put back: a flag's new place may be
        // where another was.
        let flagged: Vec<Address> = self
            .calc
            .volatile
            .range(grid.clone()..)
            .take_while(|at| grid.covers(at))
            .filter(|at| mv.address(at).is_some())
            .cloned()
            .collect();
        for at in &flagged {
            self.calc.volatile.remove(at);
        }
        self.calc.volatile.extend(flagged.iter().filter_map(&to));
        let flagged: Vec<Address> = self
            .calc
            .inspecting
            .range(grid.clone()..)
            .take_while(|at| grid.covers(at))
            .filter(|at| mv.address(at).is_some())
            .cloned()
            .collect();
        for at in &flagged {
            self.calc.inspecting.remove(at);
        }
        self.calc.inspecting.extend(flagged.iter().filter_map(&to));
        let flagged: Vec<Address> = self
            .calc
            .dynamic
            .iter()
            .filter(|at| mv.address(at).is_some())
            .cloned()
            .collect();
        for at in &flagged {
            self.calc.dynamic.remove(at);
        }
        self.calc.dynamic.extend(flagged.iter().filter_map(&to));
        let unflagged = std::mem::take(&mut self.calc.unflagged);
        self.calc.unflagged = unflagged.iter().filter_map(&to).collect();
        let lost = self.shift_spills(&grid, mv);
        // What the change affects.
        let mut marked: Vec<Id> = s.plan.band.iter().chain(&s.plan.whole).copied().collect();
        // R209: metadata and positions can change even when the moved cells
        // keep identical values. Inspectors of a rewritten formula also need
        // its new printed text. Leave unrelated blocks alone.
        for (_, old) in &s.candidates {
            self.calc.dynamic_reads.remove(old);
            let Some(at) = to(old) else { continue };
            self.calc.dynamic_reads.remove(&at);
            if self.calc.inspecting.contains(&at)
                && let Some(id) = self.calc.graph.id(&Dependent::Formula(at.clone()))
            {
                marked.push(id);
            }
            let mut readers = Vec::new();
            self.calc.graph.dependents(&at, &mut readers);
            marked.extend(readers.into_iter().filter(|id|matches!(self.calc.graph.who(*id),Some(Dependent::Formula(at)) if self.calc.inspecting.contains(at))));
        }
        marked.extend(&s.spill_readers);
        // A spill that went with its formula's cell, or no longer
        // fits, leaves its cells: their readers, and the spills it held back
        // look again. The formula, when it is still there, too.
        for LostSpill { formula, area } in lost {
            if let Some(at) = formula
                && let Some(id) = self.calc.graph.id(&Dependent::Formula(at))
            {
                marked.push(id);
            }
            if let Some(area) = area {
                self.calc.graph.dependents_in_area(&grid, &area, &mut marked);
                marked.extend(self.spills_held_back(&grid, &area));
            }
        }
        for at in &s.spills {
            let Some(at) = to(at) else { continue };
            if let Some(id) = self.calc.graph.id(&Dependent::Formula(at.clone())) {
                marked.push(id);
            }
            // And the readers of its cells now, which may have moved onto
            // them.
            if let Some((&Step::Cell(row, column), _)) = at.path.split_last()
                && let Some(spill) = self
                    .calc
                    .spills
                    .get(&grid)
                    .and_then(|spills| spills.get(&(row, column)))
                && spill.placed
            {
                let area = spill.area;
                self.calc.graph.dependents_in_area(&grid, &area, &mut marked);
            }
        }
        let starts: Vec<Id> = s.candidates.iter().map(|(id, _)| *id).collect();
        marked.extend(self.move_error_places(mv, starts));
        for id in marked {
            if self.calc.graph.who(id).is_some() {
                self.calc.marks.mark(id);
            }
        }
        for at in s.checks {
            if let Some(at) = to(&at) {
                self.file_check(at);
            }
        }
        self.touch_volatile();
        self.rebuild_value_graph();
        self.calc.marks.partial = true;
        self.calc.moved.push((grid, axis, shift.start()));
        self.calc.built = true;
    }

    /// Error results name cells (R89): those in moved lines are written
    /// where the cells are now, from the formulas in `starts` along the
    /// readers holding them. Answers the formulas to recalculate instead: a
    /// result naming a deleted cell, or holding other values.
    fn move_error_places(&mut self, mv: Move<'_>, starts: Vec<Id>) -> Vec<Id> {
        let moved = |at: &Address| match mv.address(at) {
            None => Some(at.clone()),
            Some(to) => to,
        };
        let mut lists = HashMap::new();
        let mut seen = HashSet::new();
        let mut work = starts;
        let mut again = Vec::new();
        let mut next = Vec::new();
        while let Some(id) = work.pop() {
            if !seen.insert(id) {
                continue;
            }
            let Some(Dependent::Formula(at)) = self.calc.graph.who(id) else {
                continue;
            };
            let Some(Ok(value)) = self.calc.results.get_mut(at) else {
                continue;
            };
            match move_places(value, &moved, &mut lists) {
                Ok(None) => continue,
                Ok(Some(to)) => *value = to,
                Err(()) => {
                    again.push(id);
                    continue;
                }
            }
            self.successors(id, &mut next);
            work.extend_from_slice(&next);
        }
        again
    }

    /// Spills of the Grid move with their formulas' cells. Answers the spills
    /// that didn't come along: their formula's cell was deleted or pushed
    /// past the edge, or the spill no longer fits.
    fn shift_spills(&mut self, grid: &Address, mv: Move<'_>) -> Vec<LostSpill> {
        let Some(spills) = self.calc.spills.remove(grid) else {
            return Vec::new();
        };
        let mut kept = std::collections::BTreeMap::new();
        let mut lost = Vec::new();
        for ((row, column), spill) in spills {
            let Some(to) = mv.cell(row, column) else {
                lost.push(LostSpill {
                    formula: None,
                    area: spill.placed.then(|| shifted_area(mv, &spill.area)).flatten(),
                });
                continue;
            };
            let (down, across) = (to.0 as i64 - row as i64, to.1 as i64 - column as i64);
            let rows = (spill.area.rows.0 as i64 + down, spill.area.rows.1 as i64 + down);
            let columns = (
                spill.area.columns.0 as i64 + across,
                spill.area.columns.1 as i64 + across,
            );
            if rows.1 >= i64::from(GRID_ROWS) || columns.1 >= i64::from(GRID_COLUMNS) {
                lost.push(LostSpill {
                    formula: Some(grid.clone().then(Step::Cell(to.0, to.1))),
                    area: spill.placed.then(|| shifted_area(mv, &spill.area)).flatten(),
                });
                continue;
            }
            let area = Rect {
                rows: (rows.0 as u32, rows.1 as u32),
                columns: (columns.0 as u32, columns.1 as u32),
            };
            kept.insert(to, Spill { area, ..spill });
        }
        self.calc.spills.insert(grid.clone(), kept);
        lost
    }

    /// R42, R82: lines of `block`'s Grid moved while the graph isn't built:
    /// results, validation answers and spills move with their cells, through
    /// the same shift as the cells; those in deleted lines go. They read
    /// stale until the next recalculation, which files everything.
    pub(crate) fn shift_calc(&mut self, block: BlockId, axis: Axis, shift: LineShift) {
        let Some(grid) = self.grid_address(block) else {
            return;
        };
        let mv = Move {
            grid: &grid,
            axis,
            shift,
        };
        fn rekey<T>(map: &mut crate::fast_hash::FastMap<Address, T>, mv: Move<'_>) {
            let keys: Vec<Address> = map.keys().filter(|at| mv.address(at).is_some()).cloned().collect();
            let mut taken: Vec<(Address, T)> = keys.into_iter().filter_map(|at| map.remove_entry(&at)).collect();
            for (at, value) in taken.drain(..) {
                if let Some(Some(to)) = mv.address(&at) {
                    map.insert(to, value);
                }
            }
        }
        rekey(&mut self.calc.results, mv);
        rekey(&mut self.calc.checks, mv);
        // Everything is filed and calculated again next time.
        self.shift_spills(&grid, mv);
    }

    /// The formulas whose spills were held back by cells in `area`.
    fn spills_held_back(&self, grid: &Address, area: &Rect) -> Vec<Id> {
        self.calc
            .spills
            .get(grid)
            .into_iter()
            .flat_map(|spills| spills.iter())
            .filter(|(_, spill)| !spill.placed && spill.area.meets(area))
            .filter_map(|(&(row, column), _)| {
                let at = grid.clone().then(Step::Cell(row, column));
                self.calc.graph.id(&Dependent::Formula(at))
            })
            .collect()
    }
}
