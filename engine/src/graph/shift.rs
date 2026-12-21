//! R42, R135: rows or columns of one Grid inserted or deleted, done to the
//! graph in place. Only the Grid's own block is visited, through the
//! sections that read it (found from the block graph), and the readers
//! that sit in the Grid after the change:
//!
//! - entries for what is after the change get new line numbers, in place;
//! - a group with members or reads after the change is split into bands at
//!   it, each band grouped again (or filed plainly when alone);
//! - a reader whose read changes beyond moving (a range an insert lands
//!   inside, or a delete cuts into) is taken out and filed again;
//! - readers in deleted lines leave.
//!
//! Every read moves through `LineShift::span`, as the references themselves
//! do (`shift.rs`), so the graph stays exactly what filing the moved
//! document would give. Ids don't change: levels, marks and cycles stay.

use std::collections::{BTreeMap, BTreeSet};

use crate::address::{Address, Step};
use crate::lines::{Axis, LineShift, Shifted, SpanShifted};

use super::groups;
use super::section::Level;
use super::{Dependent, Filing, Graph, Id, Lane, NONE, PLAIN, Rect};

/// A line change of one Grid.
#[derive(Clone, Copy)]
pub(crate) struct Move<'a> {
    pub(crate) grid: &'a Address,
    pub(crate) axis: Axis,
    pub(crate) shift: LineShift,
}

/// What a line change touches, found before anything changes.
#[derive(Debug, Default)]
pub(crate) struct Plan {
    /// Readers whose read changes beyond moving: a range an insert lands
    /// inside, or a delete cuts into (or a whole column or row).
    pub(crate) band: Vec<Id>,
    /// Readers of the whole Grid, or of what holds it.
    pub(crate) whole: Vec<Id>,
    /// Readers whose own slot is in the Grid at or after the change.
    pub(crate) moved: Vec<Id>,
    /// Readers of the Grid at or after the change: what their references
    /// say may change.
    pub(crate) below: Vec<Id>,
}

impl Move<'_> {
    fn line(&self, row: u32, column: u32) -> u32 {
        if self.axis == Axis::Rows { row } else { column }
    }

    /// Where a cell goes; `None` when its line is deleted.
    pub(crate) fn cell(&self, row: u32, column: u32) -> Option<(u32, u32)> {
        match self.shift.position(self.line(row, column), self.axis.limit()) {
            Shifted::To(to) if self.axis == Axis::Rows => Some((to, column)),
            Shifted::To(to) => Some((row, to)),
            Shifted::Deleted | Shifted::PastEdge => None,
        }
    }

    /// The cell of the Grid an address is in or inside, if any.
    fn cell_of(&self, at: &Address) -> Option<(u32, u32)> {
        let depth = self.grid.path.len();
        if at.root != self.grid.root || at.path.len() <= depth || at.path[..depth] != self.grid.path[..] {
            return None;
        }
        match at.path[depth] {
            Step::Cell(row, column) => Some((row, column)),
            _ => None,
        }
    }

    /// Where an address goes: `None` when it isn't in the Grid's cells,
    /// `Some(None)` when its line is deleted.
    pub(crate) fn address(&self, at: &Address) -> Option<Option<Address>> {
        let (row, column) = self.cell_of(at)?;
        Some(self.cell(row, column).map(|(row, column)| {
            let mut at = at.clone();
            at.path[self.grid.path.len()] = Step::Cell(row, column);
            at
        }))
    }

    /// Where a range of the Grid goes; `None` when all of its lines go. A
    /// range over every line (`A:A`) stays.
    fn rect(&self, rect: &Rect) -> Option<Rect> {
        let limit = self.axis.limit();
        let (a, b) = if self.axis == Axis::Rows {
            rect.rows
        } else {
            rect.columns
        };
        if a == 0 && b == limit - 1 {
            return Some(*rect);
        }
        let to = match self.shift.span(a, b, limit) {
            SpanShifted::To(a, b) => (a, b),
            SpanShifted::Deleted => return None,
            // Refused before anything moves.
            SpanShifted::PastEdge => (a, b),
        };
        Some(if self.axis == Axis::Rows {
            Rect { rows: to, ..*rect }
        } else {
            Rect { columns: to, ..*rect }
        })
    }

    /// What a filing reads after the change; `None` when it reads nothing
    /// (its reference is deleted).
    pub(crate) fn filing(&self, filing: &Filing) -> Option<Filing> {
        match filing {
            // Only the Grid's own cells move; a read of another kind of
            // position in it reads nothing there (R43).
            Filing::Area(container, Lane::Cell, rect) if container == self.grid => {
                Some(Filing::Area(container.clone(), Lane::Cell, self.rect(rect)?))
            }
            Filing::Area(container, lane, rect) => match self.address(container) {
                None => Some(filing.clone()),
                Some(to) => Some(Filing::Area(to?, *lane, *rect)),
            },
            Filing::Whole(at) => match self.address(at) {
                None => Some(filing.clone()),
                Some(to) => Some(Filing::Whole(to?)),
            },
            Filing::Name(_) => Some(filing.clone()),
        }
    }

    /// Every line from `from` on, across the whole other axis.
    fn lines_from(&self, from: u32, to: u32) -> Rect {
        match self.axis {
            Axis::Rows => Rect {
                rows: (from, to),
                columns: (0, Axis::Columns.limit() - 1),
            },
            Axis::Columns => Rect {
                rows: (0, Axis::Rows.limit() - 1),
                columns: (from, to),
            },
        }
    }

    /// The first old line that moves by `delta`, and `delta`.
    fn moving(&self) -> (u32, i64) {
        match self.shift {
            LineShift::Insert { at, count } => (at, i64::from(count)),
            LineShift::Delete { at, count } => (at + count, -i64::from(count)),
        }
    }
}

fn add(v: u32, delta: i64) -> u32 {
    (i64::from(v) + delta) as u32
}

impl Graph {
    /// The node of a section at the Grid's path.
    fn grid_node<'a>(&'a self, reader: crate::address::Root, grid: &Address) -> Option<&'a Level> {
        let mut node = self.sections.get(&(grid.root, reader))?;
        for step in &grid.path {
            node = node.children.get(step)?;
        }
        Some(node)
    }

    fn readers_of(&self, grid: &Address) -> Vec<crate::address::Root> {
        self.links
            .get(&grid.root)
            .map(|readers| readers.keys().copied().collect())
            .unwrap_or_default()
    }

    /// What a line change touches (see `Plan`).
    pub(crate) fn plan(&self, mv: Move<'_>) -> Plan {
        let mut plan = Plan::default();
        let limit = mv.axis.limit();
        let grid = mv.grid;
        match mv.shift {
            // A range holding the lines on both sides of an insert grows. At
            // the first line, a range over every line does.
            LineShift::Insert { at, .. } => {
                let (before, after) = if at > 0 { (at - 1, at) } else { (0, limit - 1) };
                let mut ids = Vec::new();
                self.dependents_in_area(grid, &mv.lines_from(before, before), &mut plan.band);
                self.dependents_in_area(grid, &mv.lines_from(after, after), &mut ids);
                let after: BTreeSet<Id> = ids.into_iter().collect();
                plan.band.retain(|id| after.contains(id));
            }
            LineShift::Delete { at, count } => {
                let last = at + count.max(1) - 1;
                self.dependents_in_area(grid, &mv.lines_from(at, last), &mut plan.band);
            }
        }
        plan.band.sort_unstable();
        plan.band.dedup();
        self.readers_of_whole(grid, &mut plan.whole);
        self.dependents_in_area(grid, &mv.lines_from(mv.shift.start(), limit - 1), &mut plan.below);
        plan.below.sort_unstable();
        plan.below.dedup();
        // The readers in the Grid's cells: for rows, those after the change
        // are one run of the map; for columns, every row has some.
        let start = mv.shift.start();
        for kind in [Dependent::Formula, Dependent::Check] {
            let from = match mv.axis {
                Axis::Rows => kind(grid.clone().then(Step::Cell(start, 0))),
                Axis::Columns => kind(grid.clone()),
            };
            let same = |d: &Dependent| std::mem::discriminant(d) == std::mem::discriminant(&from);
            plan.moved.extend(
                self.ids
                    .range(from.clone()..)
                    .take_while(|(who, _)| same(who) && grid.covers(who.address()))
                    .filter(|(who, _)| mv.cell_of(who.address()).is_some_and(|(r, c)| mv.line(r, c) >= start))
                    .map(|(_, &id)| id),
            );
        }
        plan
    }

    /// The readers of the last `count` lines of the axis: those an insert of
    /// `count` lines could push past the edge.
    pub(crate) fn readers_at_edge(&self, mv: Move<'_>, count: u32) -> Vec<Id> {
        let limit = mv.axis.limit();
        let mut out = Vec::new();
        self.dependents_in_area(mv.grid, &mv.lines_from(limit - count.min(limit), limit - 1), &mut out);
        out.sort_unstable();
        out.dedup();
        out
    }

    /// Does a line change to the graph (see the module). `plain` holds what
    /// each plain reader of `plan.band`, and each plain reader in deleted
    /// lines, read before it; checks among the readers it touches are taken
    /// out by the caller first. Answers the readers that left.
    pub(crate) fn shift(&mut self, mv: Move<'_>, plan: &Plan, plain: Vec<(Id, Vec<Filing>)>) -> Vec<Id> {
        let start = mv.shift.start();
        let limit = mv.axis.limit();
        let after = mv.lines_from(start, limit - 1);
        // Groups with members, or reads, at or after the change.
        let mut touched = BTreeSet::new();
        for &id in &plan.moved {
            if let Some(&g) = self.of.get(id as usize)
                && g != NONE
            {
                touched.insert(g);
            }
        }
        let readers = self.readers_of(mv.grid);
        let mut hits = Vec::new();
        for &reader in &readers {
            if let Some(node) = self.grid_node(reader, mv.grid) {
                hits.clear();
                node.meeting(Lane::Cell, &after, &mut hits);
                node.inside(Lane::Cell, &after, &mut hits);
                touched.extend(
                    hits.iter()
                        .filter(|&&e| e & PLAIN == 0)
                        .map(|&e| self.entries[e as usize].0),
                );
            }
        }
        // Out of the graph; each comes back in bands after the change.
        let mut taken = Vec::new();
        for g in touched {
            if self.groups[g as usize].is_none() {
                continue;
            }
            let group = self.take_group(g);
            for &id in &group.ids {
                if id != NONE {
                    self.of[id as usize] = NONE;
                }
            }
            taken.push(group);
        }
        for (id, filings) in &plain {
            self.unfile_plain(*id, filings);
        }
        // What is left after the change moves by the same amount.
        for reader in readers {
            self.translate(reader, mv);
        }
        // Readers in the Grid move, or leave with their lines.
        let mut left = Vec::new();
        let mut moving = Vec::new();
        for &id in &plan.moved {
            let Some(who) = self.who[id as usize].take() else {
                continue;
            };
            self.ids.remove(&who);
            let to = mv.address(who.address()).flatten();
            match to {
                Some(at) => moving.push((
                    id,
                    match who {
                        Dependent::Formula(_) => Dependent::Formula(at),
                        Dependent::Check(_) => Dependent::Check(at),
                    },
                )),
                None => left.push(id),
            }
        }
        for (id, who) in moving {
            self.ids.insert(who.clone(), id);
            self.who[id as usize] = Some(who);
        }
        for &id in &left {
            self.sources[id as usize] = None;
            self.of[id as usize] = NONE;
            self.free.push(id);
        }
        let gone: BTreeSet<Id> = left.iter().copied().collect();
        for group in taken {
            self.shift_group(group, mv, &gone);
        }
        for (id, read) in plain {
            if !gone.contains(&id) {
                let read: Vec<Filing> = read.iter().filter_map(|f| mv.filing(f)).collect();
                self.file_plain(id, &read);
            }
        }
        left
    }

    /// Files a group again after a line change, split into bands: within a
    /// band every member and every read moves the same way, so the band is
    /// one group again, its shape worked out from its first and last member.
    /// Bands are cut where the members' lines cross the change, and where a
    /// read relative to the member does. A lone member is filed plainly.
    fn shift_group(&mut self, group: groups::Group, mv: Move<'_>, gone: &BTreeSet<Id>) {
        let start = mv.shift.start();
        let (from, _) = mv.moving();
        let own = group.grid == *mv.grid;
        let along = group.down == (mv.axis == Axis::Rows);
        let mut cuts: Vec<i64> = Vec::new();
        if along {
            if own {
                cuts.extend([i64::from(start), i64::from(from)]);
            }
            for pattern in &group.patterns {
                if let groups::Pattern::Area {
                    container,
                    lane: Lane::Cell,
                    along,
                    ..
                } = pattern
                    && container == mv.grid
                {
                    for end in [along.0, along.1] {
                        if let groups::End::Relative(d) = end {
                            cuts.extend([i64::from(start) - d, i64::from(from) - d]);
                        }
                    }
                }
            }
        }
        let count = group.ids.len();
        let (first, step) = (i64::from(group.first), i64::from(group.step));
        let mut bounds: Vec<usize> = cuts
            .into_iter()
            .map(|y| ((y - first + step - 1).div_euclid(step)).clamp(0, count as i64) as usize)
            .collect();
        bounds.extend([0, count]);
        bounds.sort_unstable();
        bounds.dedup();
        // Where a member's cell is after the change.
        let place = |line: u32| -> Option<(u32, u32)> {
            let (row, column) = if group.down {
                (line, group.line)
            } else {
                (group.line, line)
            };
            if own { mv.cell(row, column) } else { Some((row, column)) }
        };
        for pair in bounds.windows(2) {
            let (mut low, mut high) = (pair[0], pair[1]);
            while low < high && (group.ids[low] == NONE || gone.contains(&group.ids[low])) {
                low += 1;
            }
            while high > low && (group.ids[high - 1] == NONE || gone.contains(&group.ids[high - 1])) {
                high -= 1;
            }
            if low == high {
                continue;
            }
            let members = &group.ids[low..high];
            let live = members.iter().filter(|&&id| id != NONE).count() as u32;
            let read = |i: usize| -> Vec<Filing> { group.filings_at(i).iter().filter_map(|f| mv.filing(f)).collect() };
            let (Some(a), Some(b)) = (place(group.line_of(low)), place(group.line_of(high - 1))) else {
                continue;
            };
            let line_of = |cell: (u32, u32)| if group.down { cell.0 } else { cell.1 };
            let across_of = |cell: (u32, u32)| if group.down { cell.1 } else { cell.0 };
            let shape = (live >= 2)
                .then(|| groups::patterns(&read(low), line_of(a), &read(high - 1), line_of(b), group.down))
                .flatten();
            match shape {
                Some(patterns) => {
                    let band = groups::Group {
                        grid: group.grid.clone(),
                        down: group.down,
                        line: across_of(a),
                        first: line_of(a),
                        step: group.step,
                        ids: members.to_vec(),
                        live,
                        entries: vec![0; patterns.len()],
                        patterns,
                    };
                    self.add_group(band);
                }
                None => {
                    for (i, &id) in group.ids.iter().enumerate().take(high).skip(low) {
                        if id != NONE {
                            self.file_plain(id, &read(i));
                        }
                    }
                }
            }
        }
    }

    /// Moves every entry of one reader's section of the Grid that is after
    /// the change, by the change's size. What meets the change itself was
    /// taken out before.
    fn translate(&mut self, reader: crate::address::Root, mv: Move<'_>) {
        let Some(mut node) = self.sections.get_mut(&(mv.grid.root, reader)) else {
            return;
        };
        for step in &mv.grid.path {
            let Some(child) = node.children.get_mut(step) else {
                return;
            };
            node = child;
        }
        let (from, delta) = mv.moving();
        let start = mv.shift.start();
        // Only the Grid's own cells move (R43).
        if let Some(cells) = node.lanes.get_mut(&Lane::Cell) {
            match mv.axis {
                Axis::Rows => {
                    for column in cells.columns.values_mut() {
                        column.translate(from, delta);
                    }
                    for (rect, _) in &mut cells.wide {
                        if rect.rows.0 >= from {
                            rect.rows = (add(rect.rows.0, delta), add(rect.rows.1, delta));
                        }
                    }
                }
                Axis::Columns => {
                    let tail = cells.columns.split_off(&start);
                    for (column, index) in tail {
                        if column >= from {
                            cells.columns.insert(add(column, delta), index);
                        } else {
                            debug_assert!(index.is_empty(), "a deleted column still read");
                        }
                    }
                    for (rect, _) in &mut cells.wide {
                        if rect.columns.0 >= from {
                            rect.columns = (add(rect.columns.0, delta), add(rect.columns.1, delta));
                        }
                    }
                }
            }
        }
        let moved: Vec<Step> = match mv.axis {
            Axis::Rows => node
                .children
                .range(Step::Cell(start, 0)..)
                .map(|(step, _)| *step)
                .filter(|step| matches!(step, Step::Cell(..)))
                .collect(),
            Axis::Columns => node
                .children
                .keys()
                .copied()
                .filter(|step| matches!(step, Step::Cell(_, column) if *column >= start))
                .collect(),
        };
        let mut taken: BTreeMap<Step, Level> = BTreeMap::new();
        for step in moved {
            if let Some(level) = node.children.remove(&step) {
                taken.insert(step, level);
            }
        }
        for (step, level) in taken {
            let Step::Cell(row, column) = step else { continue };
            let line = if mv.axis == Axis::Rows { row } else { column };
            if line < from {
                debug_assert!(level.is_empty(), "a deleted cell still read");
                continue;
            }
            let to = if mv.axis == Axis::Rows {
                Step::Cell(add(row, delta), column)
            } else {
                Step::Cell(row, add(column, delta))
            };
            node.children.insert(to, level);
        }
    }

    /// A reader's source, after its formula was written again.
    pub(crate) fn set_source(&mut self, id: Id, source: super::Source) {
        if let Some(slot) = self.sources.get_mut(id as usize)
            && slot.is_some()
        {
            *slot = Some(source);
        }
    }
}
