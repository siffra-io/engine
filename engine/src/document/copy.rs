//! R31, R55, R149: `copy_cells`, between a block's Grid, Table, List or
//! Array, for paste inside the app.

use crate::address::{Address, Step};
use crate::document::{BlockId, DATA, Document};
use crate::error::EngineError;
use crate::shared::{Shared, Text};
use crate::slot::{Input, Slot};
use crate::table::Table;
use crate::value::Value;

/// What a block's `data` is, for copying.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum DataKind {
    Grid,
    Table,
    List,
    Array,
}

/// What a copy read: each cell by its offset from the top left, and the
/// rectangle's height and width. A Table's field names come along, for a
/// header row in a Grid and for fields a Table adds.
pub(crate) struct Copied {
    pub(crate) cells: Vec<((u32, u32), Slot)>,
    pub(crate) height: u32,
    pub(crate) width: u32,
    pub(crate) names: Vec<Text>,
}

impl Copied {
    fn at(&self, offset: (u32, u32)) -> Slot {
        self.cells
            .iter()
            .find(|(at, _)| *at == offset)
            .map_or_else(Slot::empty, |(_, slot)| slot.clone())
    }
}

/// A record as it is pasted: a formula taken out of where it was, so its
/// relative parts count from where it lands (R55).
fn detached(mut slot: Slot) -> Slot {
    if let Input::Formula(formula) = slot.input {
        slot.input = Input::Formula(formula.detached());
    }
    slot
}

impl Document {
    /// R31, R55, R149: copies a rectangle of cells, whole records, to a top
    /// left position in another block's (or the same block's) data. Every
    /// cell of the target rectangle ends up as its source cell, blank ones
    /// cleared. Positions count from 0: rows, then columns, where a Table's
    /// columns are its fields in order and a List is one column.
    pub(crate) fn copy_cells(
        &mut self,
        from: BlockId,
        rows: (u32, u32),
        columns: (u32, u32),
        to: BlockId,
        at: (u32, u32),
    ) -> Result<(), EngineError> {
        let rows = (rows.0.min(rows.1), rows.0.max(rows.1));
        let columns = (columns.0.min(columns.1), columns.0.max(columns.1));
        let mut copied = self.copied(from, rows, columns)?;
        self.add_header(from, to, &mut copied)?;
        self.paste(to, at, &copied)
    }

    /// R149: a Table pasted into a Grid brings its field names as a header
    /// row. Answers whether it did.
    pub(crate) fn add_header(&self, from: BlockId, to: BlockId, copied: &mut Copied) -> Result<bool, EngineError> {
        let header = self.body(from)? == DataKind::Table && self.body(to)? == DataKind::Grid;
        if header {
            let header = copied.names.iter().enumerate().map(|(column, name)| {
                let text = Slot::new(Value::Literal(crate::value::Literal::Text(name.clone())));
                ((0, column as u32), text)
            });
            let mut cells: Vec<_> = header.collect();
            cells.extend(
                copied
                    .cells
                    .drain(..)
                    .map(|((row, column), slot)| ((row + 1, column), slot)),
            );
            copied.cells = cells;
            copied.height += 1;
        }
        Ok(header)
    }

    /// Writes copied cells from a top left position of a block's data, as
    /// `copy_cells` does (R149).
    pub(crate) fn paste(&mut self, to: BlockId, at: (u32, u32), copied: &Copied) -> Result<(), EngineError> {
        // R221: a locked block takes the values alone.
        let guarded;
        let copied = if self.bound(to) {
            guarded = self.values_only(to, at, copied)?;
            &guarded
        } else {
            copied
        };
        match self.body(to)? {
            DataKind::Grid => self.paste_grid(to, at, copied),
            DataKind::Table => self.change_data(to, |value| match value {
                Value::Table(table) => paste_table(Shared::make_mut(table), at, copied),
                _ => Err(EngineError::InvalidReference),
            }),
            DataKind::List => self.change_data(to, |value| match value {
                Value::List(list) => {
                    let list = Shared::make_mut(list);
                    // R149: a List takes the first column; the rest is cut.
                    if at.1 != 0 || at.0 as usize > list.len() {
                        return Err(EngineError::OutOfRange);
                    }
                    for row in 0..copied.height {
                        let slot = copied.at((row, 0));
                        let index = (at.0 + row) as usize;
                        if index < list.len() {
                            list.set(index, slot)?;
                        } else {
                            list.push(slot)?;
                        }
                    }
                    Ok(())
                }
                _ => Err(EngineError::InvalidReference),
            }),
            DataKind::Array => self.change_data(to, |value| match value {
                Value::Array(array) => {
                    let array = Shared::make_mut(array);
                    let (height, width) = (array.rows() as u32, array.columns() as u32);
                    if at.0 >= height || at.1 >= width {
                        return Err(EngineError::OutOfRange);
                    }
                    // R149: cut to the Array's size.
                    for row in 0..copied.height.min(height - at.0) {
                        for column in 0..copied.width.min(width - at.1) {
                            let slot = copied.at((row, column));
                            array.set((at.0 + row) as usize, (at.1 + column) as usize, slot)?;
                        }
                    }
                    Ok(())
                }
                _ => Err(EngineError::InvalidReference),
            }),
        }
    }

    pub(crate) fn body(&self, block: BlockId) -> Result<DataKind, EngineError> {
        let data = self.block(block).and_then(|block| block.get(DATA));
        Ok(match data.and_then(Slot::value) {
            Some(Value::Table(_)) => DataKind::Table,
            Some(Value::List(_)) => DataKind::List,
            Some(Value::Array(_)) => DataKind::Array,
            _ => {
                // Anything but a Grid answers as a Grid copy always has.
                self.grid(block)?;
                DataKind::Grid
            }
        })
    }

    /// The source rectangle's records. A rectangle past the edge of what is
    /// there answers `out_of_range`.
    pub(crate) fn copied(&self, from: BlockId, rows: (u32, u32), columns: (u32, u32)) -> Result<Copied, EngineError> {
        let (height, width) = (rows.1 - rows.0 + 1, columns.1 - columns.0 + 1);
        let mut copied = Copied {
            cells: Vec::new(),
            height,
            width,
            names: Vec::new(),
        };
        let offset = |row: usize, column: usize| (row as u32 - rows.0, column as u32 - columns.0);
        let data = self.block(from).and_then(|block| block.get(DATA)).and_then(Slot::value);
        let fits = |count: usize, end: u32| (end as usize) < count;
        match (self.body(from)?, data) {
            (DataKind::Table, Some(Value::Table(table))) => {
                if !fits(table.row_count(), rows.1) || !fits(table.fields().len(), columns.1) {
                    return Err(EngineError::OutOfRange);
                }
                let fields = &table.fields()[columns.0 as usize..=columns.1 as usize];
                copied.names = fields.iter().map(|field| field.name.clone()).collect();
                for row in rows.0 as usize..=rows.1 as usize {
                    for (index, field) in fields.iter().enumerate() {
                        if let Some(slot) = table.get(row, field.id) {
                            let at = offset(row, columns.0 as usize + index);
                            copied.cells.push((at, detached(slot.clone())));
                        }
                    }
                }
            }
            (DataKind::List, Some(Value::List(list))) => {
                if columns != (0, 0) || !fits(list.len(), rows.1) {
                    return Err(EngineError::OutOfRange);
                }
                for row in rows.0 as usize..=rows.1 as usize {
                    if let Some(slot) = list.get(row) {
                        copied.cells.push((offset(row, 0), detached(slot.clone())));
                    }
                }
            }
            (DataKind::Array, Some(Value::Array(array))) => {
                if !fits(array.rows(), rows.1) || !fits(array.columns(), columns.1) {
                    return Err(EngineError::OutOfRange);
                }
                for row in rows.0 as usize..=rows.1 as usize {
                    for column in columns.0 as usize..=columns.1 as usize {
                        if let Some(slot) = array.get(row, column) {
                            copied.cells.push((offset(row, column), detached(slot.clone())));
                        }
                    }
                }
            }
            _ => {
                if !inside_grid(rows.0, columns.0, (height - 1, width - 1)) {
                    return Err(EngineError::OutOfRange);
                }
                // Each record as it reads now, taken out of its Grid
                // (`grid_lag.rs`).
                let grid = self.grid(from)?;
                for ((row, column), slot) in grid.range(rows.0..rows.1 + 1, columns.0..columns.1 + 1) {
                    let slot = grid.current_slot(row, column, slot).into_owned();
                    copied
                        .cells
                        .push((offset(row as usize, column as usize), detached(slot)));
                }
            }
        }
        Ok(copied)
    }

    /// Into a Grid: the target rectangle is cleared where the source is
    /// blank.
    pub(crate) fn paste_grid(&mut self, to: BlockId, at: (u32, u32), copied: &Copied) -> Result<(), EngineError> {
        let (height, width) = (copied.height - 1, copied.width - 1);
        if !inside_grid(at.0, at.1, (height, width)) {
            return Err(EngineError::OutOfRange);
        }
        let cleared: Vec<(u32, u32)> = self
            .grid(to)?
            .range(at.0..at.0 + height + 1, at.1..at.1 + width + 1)
            .map(|((row, column), _)| (row - at.0, column - at.1))
            .collect();
        let data = self.keys.intern(DATA);
        let target = |(row, column): (u32, u32)| {
            Address::block(to)
                .then(Step::Key(data))
                .then(Step::Cell(at.0 + row, at.1 + column))
        };
        let filled: std::collections::BTreeSet<(u32, u32)> = copied.cells.iter().map(|(offset, _)| *offset).collect();
        for offset in cleared.into_iter().filter(|offset| !filled.contains(offset)) {
            let cell = target(offset);
            self.tracked(&cell, |doc| doc.set_slot(&cell, Slot::empty()))?;
        }
        for (offset, slot) in &copied.cells {
            let cell = target(*offset);
            self.tracked(&cell, |doc| doc.set_slot(&cell, slot.clone()))?;
        }
        Ok(())
    }

    /// Changes a block's `data` as one value, so the change record holds it
    /// before and after (R101, as R140's Table operations do).
    pub(crate) fn change_data(
        &mut self,
        block: BlockId,
        change: impl FnOnce(&mut Value) -> Result<(), EngineError>,
    ) -> Result<(), EngineError> {
        let at = Address::block(block).then(Step::Key(self.keys.intern(DATA)));
        let mut slot = self.peek(&at).ok_or(EngineError::MissingProperty)?;
        let Input::Value(mut value) = slot.input else {
            return Err(EngineError::InvalidReference);
        };
        change(&mut value)?;
        slot.input = Input::Value(value);
        self.tracked(&at, |doc| doc.set_slot(&at, slot)).map(|_| ())
    }
}

/// Whether a rectangle from a top left cell stays inside a Grid's limits.
pub(crate) fn inside_grid(row: u32, column: u32, span: (u32, u32)) -> bool {
    let limits = (crate::limits::GRID_ROWS, crate::limits::GRID_COLUMNS);
    row.checked_add(span.0).is_some_and(|end| end < limits.0)
        && column.checked_add(span.1).is_some_and(|end| end < limits.1)
}

/// Into a Table, by position (R149): fields from the column `at.1` on, in
/// order; a column past the last field adds one, and a row past the last
/// row adds one. Calculated cells are passed over (R239).
pub(crate) fn paste_table(table: &mut Table, at: (u32, u32), copied: &Copied) -> Result<(), EngineError> {
    let columns = written_columns(table, at.1, copied.width)?;
    grow_table(table, at, copied)?;
    let fields = table.fields();
    let columns: Vec<_> = columns
        .into_iter()
        .map(|column| (column, fields[(at.1 + column) as usize].id))
        .collect();
    for row in 0..copied.height {
        for &(column, field) in &columns {
            table.set((at.0 + row) as usize, field, copied.at((row, column)))?;
        }
    }
    Ok(())
}

/// The columns of a paste that write a Table's cells: every one but those
/// over a calculated field. A paste with none answers `calculated_field`
/// (R239).
pub(crate) fn written_columns(table: &Table, at: u32, width: u32) -> Result<Vec<u32>, EngineError> {
    let calculated = table.calculated_positions();
    let columns: Vec<u32> = (0..width)
        .filter(|column| !calculated.contains(&(at.saturating_add(*column) as usize)))
        .collect();
    if columns.is_empty() {
        return Err(EngineError::CalculatedField);
    }
    Ok(columns)
}

/// Makes room in a Table for what a paste writes from `at` (R149): fields
/// past the last one are added, then rows past the last row.
pub(crate) fn grow_table(table: &mut Table, at: (u32, u32), copied: &Copied) -> Result<(), EngineError> {
    if at.0 as usize > table.row_count() || at.1 as usize > table.fields().len() {
        return Err(EngineError::OutOfRange);
    }
    let wanted = (at.1 + copied.width) as usize;
    while table.fields().len() < wanted {
        let index = table.fields().len() - at.1 as usize;
        let name = new_field_name(table, copied.names.get(index));
        table.add_field(&name)?;
    }
    while table.row_count() < (at.0 + copied.height) as usize {
        let empty = vec![Slot::empty(); table.fields().len()];
        table.insert_row(table.row_count(), empty)?;
    }
    Ok(())
}

/// A name for a field a paste adds: the source field's name when the Table
/// doesn't have it, else `Field N` by its position (from 1), as the app
/// names new fields, with N raised until the name is free.
fn new_field_name(table: &Table, source: Option<&Text>) -> String {
    if let Some(name) = source
        && table.field_id(name).is_none()
    {
        return name.to_string();
    }
    (table.fields().len() + 1..)
        .map(|n| format!("Field {n}"))
        .find(|name| table.field_id(name).is_none())
        .unwrap_or_default()
}
