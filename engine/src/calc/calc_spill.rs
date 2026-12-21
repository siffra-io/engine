//! R84, R85: where a spilling result goes, and writing results and spills
//! back, so the slots they cover read them and their readers are marked.

use crate::address::{Address, Step};
use crate::calc::Spill;
use crate::document::Document;
use crate::error::EngineError;
use crate::graph::{Dependent, Id, Rect};
use crate::kinds::ErrorKind;
use crate::limits::{GRID_COLUMNS, GRID_ROWS};
use crate::read::Here;
use crate::shared::Shared;
use crate::value::{ErrorValue, Value};

impl Document {
    /// Where a spilling result goes (R84, R85). Outside a Grid cell
    /// nothing spills and the value is the result. An empty result is `#CALC!`; one past the Grid's
    /// edge, one onto cells that hold something, and one over a drawn spill
    /// whose formula's cell comes first in reading order are `#SPILL!`.
    /// Blockers are looked at first, so the answer
    /// doesn't depend on what was calculated before.
    pub(crate) fn spill(&self, at: &Address, value: Value) -> (Result<Value, EngineError>, Option<Spill>) {
        // Only a Grid cell spills; anywhere else the value is returned
        // unchanged.
        let Some((&Step::Cell(row, column), grid)) = at.path.split_last() else {
            return (Ok(value), None);
        };
        let grid = Address {
            root: at.root,
            path: grid.to_vec(),
        };
        let (rows, columns) = match &value {
            Value::Array(array) => (array.rows() as u64, array.columns() as u64),
            Value::List(list) => (list.len() as u64, 1),
            _ => (1, 1),
        };
        let refused = |kind: ErrorKind, addresses: Vec<Address>| {
            Ok(Value::Error(Shared::new(ErrorValue {
                kind,
                origin: Some(at.clone()),
                addresses: Shared::from(addresses),
                reason: None,
            })))
        };
        if rows == 0 || columns == 0 {
            return (refused(ErrorKind::Calc, Vec::new()), None);
        }
        if u64::from(row) + rows > u64::from(GRID_ROWS) || u64::from(column) + columns > u64::from(GRID_COLUMNS) {
            return (refused(ErrorKind::Spill, Vec::new()), None);
        }
        let area = Rect {
            rows: (row, row + rows as u32 - 1),
            columns: (column, column + columns as u32 - 1),
        };
        let blocked = Spill { area, placed: false };
        // R85: a spill never overwrites. Cells holding a value or a formula
        // block it; a cell with only a style or validation holds nothing.
        let mut blocking = Vec::new();
        if let Ok(Here::Value(Value::Grid(cells))) = self.walk(&grid) {
            for ((r, c), slot) in cells.range(area.rows.0..area.rows.1 + 1, area.columns.0..area.columns.1 + 1) {
                if (r, c) != (row, column) && crate::read::holds(slot) {
                    blocking.push(grid.clone().then(Step::Cell(r, c)));
                }
            }
        }
        if !blocking.is_empty() {
            blocking.sort();
            return (refused(ErrorKind::Spill, blocking), Some(blocked));
        }
        // Of two spills over the same cells, the one whose formula's
        // cell comes first in reading order is drawn.
        let mut earlier: Vec<Address> = self
            .calc
            .spills_meeting(&grid, &area)
            .filter(|(anchor, _)| *anchor < (row, column))
            .map(|(anchor, _)| grid.clone().then(Step::Cell(anchor.0, anchor.1)))
            .collect();
        if !earlier.is_empty() {
            earlier.sort();
            return (refused(ErrorKind::Spill, earlier), Some(blocked));
        }
        (Ok(value), Some(Spill { area, placed: true }))
    }

    /// Writes a formula's result back (R131), and its spill. The readers of
    /// cells a spill is drawn over, or was, are marked dirty: a spilled value
    /// isn't stored in those cells, so the graph can't see it (R84).
    pub(crate) fn write(&mut self, at: &Address, value: Result<Value, EngineError>, spill: Option<Spill>) {
        // Done first, so readers the old spill marks are marked with what
        // they read after them (a loop through a spill, gate 6).
        if let Some(id) = self.calc.graph.id(&Dependent::Formula(at.clone())) {
            self.calc.marks.clear(id);
        }
        self.put_result(at, value, spill);
    }

    /// The result and spill, without touching the dirty list: a loop's
    /// members leave it together, before any of them is written.
    pub(crate) fn put_result(&mut self, at: &Address, value: Result<Value, EngineError>, spill: Option<Spill>) {
        let spilled = spill.is_some()
            || matches!(at.path.split_last(), Some((&Step::Cell(row, column), grid))
                if self.calc.spills.get(&Address { root: at.root, path: grid.to_vec() })
                    .is_some_and(|spills| spills.contains_key(&(row, column))));
        self.calc.indexes.written(at, spilled);
        self.unplace(at);
        self.calc.results.insert(at.clone(), value);
        if let (Some(spill), Some((&Step::Cell(row, column), grid))) = (spill, at.path.split_last()) {
            let grid = Address {
                root: at.root,
                path: grid.to_vec(),
            };
            if spill.placed {
                // A later spill over the same cells gives way, and one
                // held back already names this one too.
                let later: Vec<((u32, u32), bool)> = self
                    .calc
                    .spills
                    .get(&grid)
                    .into_iter()
                    .flat_map(|spills| spills.iter())
                    .filter(|(anchor, other)| **anchor > (row, column) && other.area.meets(&spill.area))
                    .map(|(anchor, other)| (*anchor, other.placed))
                    .collect();
                for (anchor, placed) in later {
                    let anchor = grid.clone().then(Step::Cell(anchor.0, anchor.1));
                    if placed {
                        self.unplace(&anchor);
                    }
                    self.mark(Dependent::Formula(anchor));
                }
                self.mark_area(&grid, &spill.area);
            }
            self.calc.spills.entry(grid).or_default().insert((row, column), spill);
        }
    }

    /// Takes away the spill of a formula's cell, marking its readers.
    pub(crate) fn unplace(&mut self, at: &Address) {
        let Some((&Step::Cell(row, column), grid)) = at.path.split_last() else {
            return;
        };
        let grid = Address {
            root: at.root,
            path: grid.to_vec(),
        };
        let Some(spill) = self
            .calc
            .spills
            .get_mut(&grid)
            .and_then(|spills| spills.remove(&(row, column)))
        else {
            return;
        };
        if spill.placed {
            self.mark_area(&grid, &spill.area);
            // Spills it held back look again.
            let waiting: Vec<(u32, u32)> = self
                .calc
                .spills
                .get(&grid)
                .into_iter()
                .flat_map(|spills| spills.iter())
                .filter(|(_, other)| !other.placed && other.area.meets(&spill.area))
                .map(|(anchor, _)| *anchor)
                .collect();
            for anchor in waiting {
                self.mark(Dependent::Formula(grid.clone().then(Step::Cell(anchor.0, anchor.1))));
            }
        }
    }

    /// Whether the formula at `at` reads a cell its spill over
    /// `area` would change, directly or through other cells and the spills
    /// of other formulas: a cell of the area, or of a later spill R85 blocks
    /// once this one is drawn (R142). Its own cell, the area's first, isn't counted: a
    /// read of it is an ordinary loop (R83).
    pub(crate) fn spill_reads_itself(&self, at: &Address, area: &Rect) -> bool {
        let Some((&Step::Cell(row, column), grid)) = at.path.split_last() else {
            return false;
        };
        let Some(me) = self.calc.graph.id(&Dependent::Formula(at.clone())) else {
            return false;
        };
        let grid = Address {
            root: at.root,
            path: grid.to_vec(),
        };
        let mut next = Vec::new();
        self.readers_around(&grid, area, (row, column), &mut next);
        // A later spill R85 blocks once this one is drawn changes its cells
        // too, and its own cell's answer.
        for (anchor, other) in self.calc.spills_meeting(&grid, area) {
            if anchor > (row, column) {
                self.value_readers_in_area(&grid, &other, &mut next);
            }
        }
        let mut seen = std::collections::HashSet::new();
        let mut found = Vec::new();
        while let Some(id) = next.pop() {
            if id == me {
                return true;
            }
            if !seen.insert(id) {
                continue;
            }
            let Some(Dependent::Formula(reader)) = self.calc.graph.who(id) else {
                continue;
            };
            found.clear();
            self.value_readers(reader, &mut found);
            next.extend_from_slice(&found);
            // A reader that spills feeds the readers of its spill too.
            if let Some((&Step::Cell(r, c), inner)) = reader.path.split_last() {
                let inner = Address {
                    root: reader.root,
                    path: inner.to_vec(),
                };
                if let Some(spill) = self.calc.spills.get(&inner).and_then(|s| s.get(&(r, c)))
                    && spill.placed
                {
                    self.readers_around(&inner, &spill.area, (r, c), &mut next);
                }
            }
        }
        false
    }

    /// The readers of a spill's cells, all but the formula's own.
    fn readers_around(&self, grid: &Address, area: &Rect, own: (u32, u32), out: &mut Vec<Id>) {
        if area.columns.1 > own.1 {
            let right = Rect {
                rows: (own.0, own.0),
                columns: (own.1 + 1, area.columns.1),
            };
            self.value_readers_in_area(grid, &right, out);
        }
        if area.rows.1 > own.0 {
            let below = Rect {
                rows: (own.0 + 1, area.rows.1),
                columns: area.columns,
            };
            self.value_readers_in_area(grid, &below, out);
        }
    }

    fn mark_area(&mut self, grid: &Address, area: &Rect) {
        let mut found = Vec::new();
        self.value_readers_in_area(grid, area, &mut found);
        self.mark_ids(&found);
    }
}
