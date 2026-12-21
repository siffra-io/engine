//! R147: the uses question. Where a validation sits: every slot
//! that points at it, and every Grid row or column and Table field that holds
//! it (R146), as few ranges as it can: cells joined into rectangles, lines
//! and items into runs. It reads the stored ids, not a window, so a block of
//! any size answers.

use std::collections::BTreeMap;

use crate::address::{Address, Keys, Step};
use crate::document::Document;
use crate::error::EngineError;
use crate::names::Named;
use crate::object::Object;
use crate::slot::{Input, Slot, ValidationId};
use crate::value::Value;
use crate::wire::answer::Located;
use crate::wire::references::OPEN;

impl Document {
    /// Uses (R147): where validation `id` sits, block by block in id order,
    /// then the named items. An id the table doesn't have answers
    /// `missing_validation`.
    pub(crate) fn validation_uses(&self, id: ValidationId) -> Result<Vec<Located>, EngineError> {
        if !self.validations.contains(id) {
            return Err(EngineError::MissingValidation);
        }
        let mut found = Uses {
            id,
            keys: &self.keys,
            out: Vec::new(),
        };
        for (&block, held) in &self.blocks {
            found.object(held.object(), &Address::block(block));
        }
        for (&name, item) in &self.names {
            if let Named::Value(slot) = &item.content {
                found.slot(slot, Address::name(name));
            }
        }
        Ok(found.out)
    }
}

struct Uses<'a> {
    id: ValidationId,
    keys: &'a Keys,
    out: Vec<Located>,
}

impl Uses<'_> {
    fn object(&mut self, object: &Object, at: &Address) {
        for (key, slot) in object.entries() {
            if let Some(key) = self.keys.id(key) {
                self.slot(slot, at.clone().then(Step::Key(key)));
            }
        }
    }

    /// A slot that isn't a cell, item or element: itself, then inside.
    fn slot(&mut self, slot: &Slot, at: Address) {
        if slot.validation == Some(self.id) {
            self.out.push(Some((at.clone(), None)));
        }
        self.inside(slot, &at);
    }

    /// The uses inside a slot's value.
    fn inside(&mut self, slot: &Slot, at: &Address) {
        let Input::Value(value) = &slot.input else {
            return;
        };
        let id = Some(self.id);
        match value {
            Value::Empty | Value::Literal(_) | Value::Error(_) | Value::Function(_) => {}
            Value::Object(object) => self.object(object, at),
            Value::List(list) => {
                let items: Vec<u32> = list
                    .iter()
                    .enumerate()
                    .filter(|(_, s)| s.validation == id)
                    .map(|(n, _)| n as u32)
                    .collect();
                for (first, last) in runs(&items) {
                    let to = (last > first).then_some(Step::Item(last));
                    self.out.push(Some((at.clone().then(Step::Item(first)), to)));
                }
                for (index, item) in list.iter().enumerate() {
                    self.inside(item, &at.clone().then(Step::Item(index as u32)));
                }
            }
            Value::Array(array) => {
                let cells = array
                    .filled_cells()
                    .filter(|(_, s)| s.validation == id)
                    .map(|((row, column), _)| (row as u32, column as u32));
                for ((r0, c0), (r1, c1)) in rectangles(cells) {
                    let to = (r1 > r0 || c1 > c0).then_some(Step::Element(r1, c1));
                    self.out.push(Some((at.clone().then(Step::Element(r0, c0)), to)));
                }
                for ((row, column), item) in array.filled_cells() {
                    self.inside(item, &at.clone().then(Step::Element(row as u32, column as u32)));
                }
            }
            Value::Table(table) => {
                for field in table.fields() {
                    if table.field_validation(field.id) == id {
                        let whole = Step::Field(field.id, OPEN);
                        self.out
                            .push(Some((at.clone().then(Step::Field(field.id, 0)), Some(whole))));
                    }
                    let rows: Vec<u32> = (0..table.row_count())
                        .filter(|&row| table.get(row, field.id).is_some_and(|s| s.validation == id))
                        .map(|row| row as u32)
                        .collect();
                    for (first, last) in runs(&rows) {
                        let to = (last > first).then_some(Step::Field(field.id, last));
                        self.out.push(Some((at.clone().then(Step::Field(field.id, first)), to)));
                    }
                }
                for row in 0..table.row_count() {
                    for field in table.fields() {
                        if let Some(cell) = table.get(row, field.id) {
                            self.inside(cell, &at.clone().then(Step::Field(field.id, row as u32)));
                        }
                    }
                }
            }
            Value::Grid(grid) => {
                // Whole rows, then whole columns, each run as one range
                // (range-end 2: open to the end of the line).
                let rows: Vec<u32> = grid
                    .row_validations()
                    .filter(|&(_, v)| Some(v) == id)
                    .map(|(l, _)| l)
                    .collect();
                for (first, last) in runs(&rows) {
                    let from = at.clone().then(Step::Cell(first, 0));
                    self.out.push(Some((from, Some(Step::Cell(last, OPEN)))));
                }
                let columns: Vec<u32> = grid
                    .column_validations()
                    .filter(|&(_, v)| Some(v) == id)
                    .map(|(l, _)| l)
                    .collect();
                for (first, last) in runs(&columns) {
                    let from = at.clone().then(Step::Cell(0, first));
                    self.out.push(Some((from, Some(Step::Cell(OPEN, last)))));
                }
                let cells = grid.cells().filter(|(_, s)| s.validation == id).map(|(cell, _)| cell);
                for ((r0, c0), (r1, c1)) in rectangles(cells) {
                    let to = (r1 > r0 || c1 > c0).then_some(Step::Cell(r1, c1));
                    self.out.push(Some((at.clone().then(Step::Cell(r0, c0)), to)));
                }
                for ((row, column), cell) in grid.cells() {
                    self.inside(cell, &at.clone().then(Step::Cell(row, column)));
                }
            }
        }
    }
}

/// Sorted positions as runs of neighbours: first and last of each.
fn runs(sorted: &[u32]) -> Vec<(u32, u32)> {
    let mut out: Vec<(u32, u32)> = Vec::new();
    for &n in sorted {
        match out.last_mut() {
            Some((_, last)) if n == *last + 1 => *last = n,
            _ => out.push((n, n)),
        }
    }
    out
}

/// Cells joined into rectangles, in reading order of their top-left cell:
/// each column's runs of rows, joined across neighbouring columns with the
/// same run. Few, though not always the fewest.
pub(crate) fn rectangles(cells: impl Iterator<Item = (u32, u32)>) -> Vec<((u32, u32), (u32, u32))> {
    let mut columns: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for (row, column) in cells {
        columns.entry(column).or_default().push(row);
    }
    // Open rectangles by their rows: (first column, last column).
    let mut open: BTreeMap<(u32, u32), (u32, u32)> = BTreeMap::new();
    let mut done = Vec::new();
    for (column, mut rows) in columns {
        rows.sort_unstable();
        let here = runs(&rows);
        let mut next = BTreeMap::new();
        for run in here {
            match open.remove(&run) {
                Some((first, last)) if last + 1 == column => {
                    next.insert(run, (first, column));
                }
                other => {
                    if let Some(closed) = other {
                        done.push((run, closed));
                    }
                    next.insert(run, (column, column));
                }
            }
        }
        done.extend(open);
        open = next;
    }
    done.extend(open);
    let mut out: Vec<((u32, u32), (u32, u32))> = done
        .into_iter()
        .map(|((r0, r1), (c0, c1))| ((r0, c0), (r1, c1)))
        .collect();
    out.sort_unstable();
    out
}
