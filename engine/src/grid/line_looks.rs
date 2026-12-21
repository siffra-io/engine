//! R62, R64: a row's or column's style and size, set or cleared by
//! `set_line_style` and `set_line_size`. A Grid's go into the change record
//! line by line; a Table or an Array is a value in a slot, so its slot's
//! record holds the value before and after (R101).

use crate::address::{Address, Root};
use crate::document::{BlockId, Document};
use crate::error::EngineError;
use crate::grid::Grid;
use crate::lines::Axis;
use crate::record::Entry;
use crate::shared::Shared;
use crate::slot::{Input, Slot, StyleId};
use crate::table::Table;
use crate::value::Value;

impl Document {
    /// Sets or clears one line's style (`size` false, a style id) or size
    /// (`size` true, 8 px steps up to 255, R219) of the Grid, Table or Array at `at`. A
    /// Table's columns are its fields, by position. Arrays have no sizes
    /// (R64): `invalid_reference`. A line past the value's edge is
    /// `out_of_range`.
    pub(crate) fn set_line_look(
        &mut self,
        at: &Address,
        axis: Axis,
        line: u32,
        size: bool,
        to: Option<u32>,
    ) -> Result<(), EngineError> {
        if !size {
            self.check_style_id(to.map(StyleId))?;
        }
        let Some(slot) = self.peek(at) else {
            self.reach(at)?;
            return Err(EngineError::MissingProperty);
        };
        match slot.value() {
            Some(Value::Grid(_)) => {
                let Root::Block(block) = at.root else {
                    return Err(EngineError::InvalidReference);
                };
                let before = self.with_grid(block, |grid| set_grid_line(grid, axis, line, size, to))?;
                if before != to {
                    self.journal_push(Entry::LineLook {
                        block,
                        axis,
                        line,
                        size,
                        before,
                        after: to,
                    });
                }
                Ok(())
            }
            Some(Value::Table(table)) => {
                let mut table = (**table).clone();
                set_table_line(&mut table, axis, line, size, to)?;
                self.replace_value(at, slot, Value::Table(Shared::new(table)))
            }
            Some(Value::Array(array)) => {
                if size {
                    return Err(EngineError::InvalidReference);
                }
                let mut array = (**array).clone();
                let style = to.map(StyleId);
                match axis {
                    Axis::Rows => array.set_row_style(line as usize, style)?,
                    Axis::Columns => array.set_column_style(line as usize, style)?,
                };
                self.replace_value(at, slot, Value::Array(Shared::new(array)))
            }
            _ => Err(EngineError::InvalidReference),
        }
    }

    /// Puts a new value in the slot at `at`, keeping its style and
    /// validation, so the record holds the value before and after.
    pub(crate) fn replace_value(&mut self, at: &Address, slot: Slot, value: Value) -> Result<(), EngineError> {
        let slot = Slot {
            input: Input::Value(value),
            ..slot
        };
        self.tracked(at, |doc| doc.set_slot(at, slot)).map(|_| ())
    }

    /// Replays a Grid line's style or size (R104).
    pub(crate) fn play_line_look(
        &mut self,
        block: BlockId,
        axis: Axis,
        line: u32,
        size: bool,
        sides: (Option<u32>, Option<u32>),
        check: bool,
    ) -> Result<(), EngineError> {
        let (from, to) = sides;
        if check {
            let grid = self.grid(block).map_err(|_| EngineError::RecordMismatch)?;
            if grid_line(grid, axis, line, size) != from {
                return Err(EngineError::RecordMismatch);
            }
        }
        self.with_grid(block, |grid| set_grid_line(grid, axis, line, size, to))
            .map(|_| ())
    }
}

fn grid_line(grid: &Grid, axis: Axis, line: u32, size: bool) -> Option<u32> {
    match (axis, size) {
        (Axis::Rows, false) => grid.row_style(line).map(|style| style.0),
        (Axis::Columns, false) => grid.column_style(line).map(|style| style.0),
        (Axis::Rows, true) => grid.row_size(line),
        (Axis::Columns, true) => grid.column_size(line),
    }
}

fn set_grid_line(
    grid: &mut Grid,
    axis: Axis,
    line: u32,
    size: bool,
    to: Option<u32>,
) -> Result<Option<u32>, EngineError> {
    Ok(match (axis, size) {
        (Axis::Rows, false) => grid.set_row_style(line, to.map(StyleId))?.map(|style| style.0),
        (Axis::Columns, false) => grid.set_column_style(line, to.map(StyleId))?.map(|style| style.0),
        (Axis::Rows, true) => grid.set_row_size(line, to)?,
        (Axis::Columns, true) => grid.set_column_size(line, to)?,
    })
}

fn set_table_line(table: &mut Table, axis: Axis, line: u32, size: bool, to: Option<u32>) -> Result<(), EngineError> {
    let line = line as usize;
    match axis {
        Axis::Rows => {
            if line >= table.row_count() {
                return Err(EngineError::OutOfRange);
            }
            if size {
                table.set_row_height(line, to)?;
            } else {
                table.set_row_style(line, to.map(StyleId))?;
            }
        }
        Axis::Columns => {
            let field = table.fields().get(line).ok_or(EngineError::OutOfRange)?.id;
            if size {
                table.set_field_width(field, to)?;
            } else {
                table.set_field_style(field, to.map(StyleId))?;
            }
        }
    }
    Ok(())
}
