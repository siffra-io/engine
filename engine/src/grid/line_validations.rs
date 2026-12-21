//! R146: a validation on a whole Grid row or column, or a Table
//! field, stored once. A cell is checked against its own validation, else
//! its row's, else its column's or field's. An empty Table cell is checked
//! by its field's validation. An empty Grid cell gets no filed check from
//! its lines: it fails when its line's validation is `required` and is
//! left alone otherwise (R230), answered from the rule without a filing,
//! so a required column costs nothing per empty cell.

use crate::address::{Address, Root, Step};
use crate::document::{BlockId, DATA, Document};
use crate::error::EngineError;
use crate::grid::Grid;
use crate::lines::Axis;
use crate::reach::Reached;
use crate::record::Entry;
use crate::shared::Shared;
use crate::slot::{Input, Slot, ValidationId};
use crate::table::Table;
use crate::value::{Literal, Value};

impl Document {
    /// Sets or clears the validation of a Grid's row or column, or of a
    /// Table's field by position (`Axis::Columns`), on the value at `at`. A
    /// Table's rows and any other value answer `invalid_reference`; a line
    /// past the edge `out_of_range`; an id not in the table
    /// `missing_validation`.
    pub(crate) fn set_line_validation(
        &mut self,
        at: &Address,
        axis: Axis,
        line: u32,
        to: Option<ValidationId>,
    ) -> Result<(), EngineError> {
        self.check_validation_id(to)?;
        let Some(slot) = self.peek(at) else {
            self.reach(at)?;
            return Err(EngineError::MissingProperty);
        };
        match slot.value() {
            Some(Value::Grid(_)) => {
                let Root::Block(block) = at.root else {
                    return Err(EngineError::InvalidReference);
                };
                let before = self.with_grid(block, |grid| grid.set_line_validation(axis, line, to))?;
                if before != to {
                    self.journal_push(Entry::LineValidation {
                        block,
                        axis,
                        line,
                        before: before.map(|id| id.0),
                        after: to.map(|id| id.0),
                    });
                    self.recheck_line(block, axis, line);
                }
                Ok(())
            }
            Some(Value::Table(table)) => {
                if axis == Axis::Rows {
                    return Err(EngineError::InvalidReference);
                }
                let field = table.fields().get(line as usize).ok_or(EngineError::OutOfRange)?.id;
                let mut table: Table = (**table).clone();
                table.set_field_validation(field, to)?;
                // The slot's change files its checks again (R80).
                self.replace_value(at, slot, Value::Table(Shared::new(table)))
            }
            _ => Err(EngineError::InvalidReference),
        }
    }

    /// Replays a Grid line's validation (R104).
    pub(crate) fn play_line_validation(
        &mut self,
        block: BlockId,
        axis: Axis,
        line: u32,
        sides: (Option<u32>, Option<u32>),
        check: bool,
    ) -> Result<(), EngineError> {
        let (from, to) = sides;
        if check {
            let grid = self.grid(block).map_err(|_| EngineError::RecordMismatch)?;
            let now = match axis {
                Axis::Rows => grid.row_validations().find(|&(at, _)| at == line),
                Axis::Columns => grid.column_validations().find(|&(at, _)| at == line),
            };
            if now.map(|(_, id)| id.0) != from {
                return Err(EngineError::RecordMismatch);
            }
            if to.is_some_and(|id| !self.validations.contains(ValidationId(id))) {
                return Err(EngineError::RecordMismatch);
            }
        }
        self.with_grid(block, |grid| grid.set_line_validation(axis, line, to.map(ValidationId)))?;
        self.recheck_line(block, axis, line);
        Ok(())
    }

    /// Files the checks of the stored cells on one Grid line again (R66).
    pub(crate) fn recheck_line(&mut self, block: BlockId, axis: Axis, line: u32) {
        if !self.calc.built {
            return;
        }
        let Ok(grid) = self.grid(block) else { return };
        let (rows, columns) = match axis {
            Axis::Rows => (line..line + 1, 0..crate::limits::GRID_COLUMNS),
            Axis::Columns => (0..crate::limits::GRID_ROWS, line..line + 1),
        };
        let cells: Vec<(u32, u32)> = grid.range(rows, columns).map(|(cell, _)| cell).collect();
        let data = self.keys.intern(DATA);
        let grid = Address::block(block).then(Step::Key(data));
        for (row, column) in cells {
            self.recheck(grid.clone().then(Step::Cell(row, column)));
        }
    }

    /// The validation the slot at `at` is checked against (R146): its own,
    /// else the one it gets from its lines or field. `None` when nothing is
    /// checked there.
    pub(crate) fn validation_at(&self, at: &Address) -> Option<ValidationId> {
        let Ok(Reached::Slot(slot)) = self.reach(at) else {
            return None;
        };
        slot.validation.or_else(|| self.inherited_validation(at, slot))
    }

    /// The validation a slot gets from the Grid lines or Table field it sits
    /// in (R146). An empty Grid cell gets none: no check is filed for it
    /// (R230 answers it from the rule's `required`).
    pub(crate) fn inherited_validation(&self, at: &Address, slot: &Slot) -> Option<ValidationId> {
        if matches!(at.path.last(), Some(Step::Cell(..))) && !holds(slot) {
            return None;
        }
        self.line_validation_at(at)
    }

    /// R230: whether the slot at `at` is an empty Grid cell with no
    /// validation of its own whose row's, else column's, validation is
    /// `required`. Such a cell fails; `required` is a constant (a formula
    /// there is a misfit, which flags nothing, R146), so nothing is run.
    pub(crate) fn required_of_its_line(&self, at: &Address) -> bool {
        if !matches!(at.path.last(), Some(Step::Cell(..))) {
            return false;
        }
        match self.reach(at) {
            // A cell the Grid doesn't store holds nothing.
            Ok(Reached::Blank) => {}
            Ok(Reached::Slot(slot)) if slot.validation.is_none() && !holds(slot) => {}
            _ => return false,
        }
        self.line_validation_at(at)
            .and_then(|id| self.validations.get(id))
            .and_then(|rule| rule.get("required"))
            .is_some_and(|slot| matches!(slot.input, Input::Value(Value::Literal(Literal::Boolean(true)))))
    }

    /// The validation of the Grid lines or Table field the slot at `at` sits
    /// in, whatever the slot holds.
    pub(crate) fn line_validation_at(&self, at: &Address) -> Option<ValidationId> {
        let (last, path) = at.path.split_last()?;
        let parent = Address {
            root: at.root,
            path: path.to_vec(),
        };
        let Ok(Reached::Slot(holder)) = self.reach(&parent) else {
            return None;
        };
        line_in(holder.value()?, last)
    }
}

/// The validation of the Grid lines or Table field that `step` reaches in
/// `value`, whatever the slot there holds.
pub(crate) fn line_in(value: &Value, step: &Step) -> Option<ValidationId> {
    match (value, step) {
        (Value::Grid(grid), Step::Cell(row, column)) => grid.line_validation(*row, *column),
        (Value::Table(table), Step::Field(field, _)) => table.field_validation(*field),
        _ => None,
    }
}

/// Whether a slot holds something: a formula, or a value that isn't Empty.
fn holds(slot: &Slot) -> bool {
    match &slot.input {
        Input::Value(value) => !value.is_empty(),
        Input::Formula(_) | Input::Text(_) => true,
    }
}

/// A Grid cell's validation from its row, else its column, when the cell
/// holds something: no check is filed for an empty Grid cell (R146, R230).
pub(crate) fn from_grid(grid: &Grid, row: u32, column: u32, slot: &Slot) -> Option<ValidationId> {
    if holds(slot) {
        grid.line_validation(row, column)
    } else {
        None
    }
}
