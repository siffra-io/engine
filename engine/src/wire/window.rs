//! R112: a window, the cells of one block in view. The answer holds the
//! block's size, the row heights and column widths in view, a table's fields
//! in view, then one list of positions for the cells with something to draw
//! and one lane per kind of information, each starting on an 8-byte line so
//! the page reads it in place (`Uint32Array`, `Uint8Array`, `Float64Array`).
//!
//! A cell is filled when it is stored, lies under a drawn spill, carries a
//! comment, or sits in a styled row or column (R112). Its position is its
//! place in reading order inside the window, from 0.

use std::collections::BTreeSet;

use crate::address::Keys;
use crate::address::{Address, Root, Step};
use crate::document::{DATA, Document};
use crate::error::EngineError;
use crate::kinds::ErrorKind;
use crate::limits::{GRID_COLUMNS, GRID_ROWS};
use crate::slot::Slot;
use crate::table::FieldId;
use crate::value::Reason;
use crate::value::{Literal, Value};
use crate::wire::answer::read_fields;
use crate::wire::bytes::{ByteReader, ByteWriter, malformed};
use crate::wire::codes::{error_byte, error_of, flag, kind, lane};
use crate::wire::references::KeyTable;
use crate::wire::request::WindowAsk;
use crate::wire::values::{read_reason, write_reason};

/// One filled cell's value, as the kinds and values lanes carry it (R112).
/// A container is drawn by its kind and its size: rows, then columns (R139).
#[derive(Clone, Debug, PartialEq)]
pub enum Drawn {
    Empty,
    Number(f64),
    Text(String),
    Boolean(bool),
    Date(f64),
    Time(f64),
    DateTime(f64),
    Duration(f64),
    Error(ErrorKind),
    /// A container's kind byte, rows and columns (R139).
    Container(u8, u32, u32),
}

/// A window's answer (R112). Lines count from 0 here, from 1 on the wire.
#[derive(Clone, Debug, Default)]
pub struct Window {
    /// The block's row count.
    pub rows: u32,
    /// The block's column count.
    pub columns: u32,
    /// Rows in view with their own height: row and height in 8 px steps.
    pub row_sizes: Vec<(u32, u32)>,
    /// Columns in view with their own width: column and width in 8 px steps.
    pub column_sizes: Vec<(u32, u32)>,
    /// A Table's fields in view: id and name.
    pub fields: Vec<(FieldId, String)>,
    /// Each filled cell's place in reading order inside the window, from 0.
    pub positions: Vec<u32>,
    /// Each filled cell's value, in the order of `positions`.
    pub values: Vec<Drawn>,
    /// Each filled cell's style id, when asked for.
    pub styles: Option<Vec<u32>>,
    /// Each filled cell's flags byte (`codes::flag`), when asked for.
    pub flags: Option<Vec<u8>>,
    /// Each filled cell's validation rule id, when asked for.
    pub validations: Option<Vec<u32>>,
    /// Why, for each filled cell whose error says so: its place in
    /// `positions`, from 0, and the reason (R141).
    pub reasons: Vec<(u32, Reason)>,
}

impl Drawn {
    fn of(value: &Value) -> Drawn {
        match value {
            Value::Empty => Drawn::Empty,
            Value::Literal(Literal::Number(n)) => Drawn::Number(*n),
            Value::Literal(Literal::Text(text)) => Drawn::Text(text.to_string()),
            Value::Literal(Literal::Boolean(b)) => Drawn::Boolean(*b),
            Value::Literal(Literal::Date(n)) => Drawn::Date(*n),
            Value::Literal(Literal::Time(n)) => Drawn::Time(*n),
            Value::Literal(Literal::DateTime(n)) => Drawn::DateTime(*n),
            Value::Literal(Literal::Duration(n)) => Drawn::Duration(*n),
            Value::Error(error) => Drawn::Error(error.kind),
            Value::Object(object) => Drawn::Container(kind::OBJECT, count(object.len()), 1),
            Value::List(list) => Drawn::Container(kind::LIST, count(list.len()), 1),
            Value::Array(array) => Drawn::Container(kind::ARRAY, count(array.rows()), count(array.columns())),
            Value::Table(table) => Drawn::Container(kind::TABLE, count(table.row_count()), count(table.fields().len())),
            // A Grid is only ever a block's `data` (R21), never a cell's.
            Value::Grid(_) => Drawn::Empty,
            // R182: never in a cell; drawn as the `#CALC!` it reads as.
            Value::Function(_) => Drawn::Error(crate::kinds::ErrorKind::Calc),
        }
    }

    fn kind(&self) -> u8 {
        match self {
            Drawn::Empty => kind::EMPTY,
            Drawn::Number(_) => kind::NUMBER,
            Drawn::Text(_) => kind::TEXT,
            Drawn::Boolean(_) => kind::BOOLEAN,
            Drawn::Date(_) => kind::DATE,
            Drawn::Time(_) => kind::TIME,
            Drawn::DateTime(_) => kind::DATETIME,
            Drawn::Duration(_) => kind::DURATION,
            Drawn::Error(_) => kind::ERROR,
            Drawn::Container(kind, ..) => *kind,
        }
    }
}

/// A size as 4 bytes; a container's never reaches `u32::MAX` (R90).
fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

pub(super) fn lines(w: &mut ByteWriter, lines: &[(u32, u32)]) {
    w.count(lines.len());
    for &(line, units) in lines {
        w.u32(line.saturating_add(1));
        w.u32(units);
    }
}

pub(super) fn read_lines(r: &mut ByteReader<'_>) -> Result<Vec<(u32, u32)>, EngineError> {
    let count = r.count(8)?;
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        let line = r.u32()?.checked_sub(1).ok_or_else(malformed)?;
        out.push((line, r.u32()?));
    }
    Ok(out)
}

/// Writes a window's answer (R112).
pub(crate) fn write_window(w: &mut ByteWriter, window: &Window, keys: &Keys) -> Result<(), EngineError> {
    w.u32(window.rows);
    w.u32(window.columns);
    lines(w, &window.row_sizes);
    lines(w, &window.column_sizes);
    w.count(window.fields.len());
    for (id, name) in &window.fields {
        w.u32(id.0);
        w.text(name);
    }
    w.count(window.positions.len());
    let mut lanes = 0;
    for (bit, present) in [
        (lane::STYLES, window.styles.is_some()),
        (lane::FLAGS, window.flags.is_some()),
        (lane::VALIDATIONS, window.validations.is_some()),
    ] {
        if present {
            lanes |= bit;
        }
    }
    w.u8(lanes);
    w.align();
    for &position in &window.positions {
        w.u32(position);
    }
    w.align();
    for value in &window.values {
        w.u8(value.kind());
    }
    w.align();
    for value in &window.values {
        // R139: a container's seat is its rows and columns, two raw u32s,
        // never an f64 (a NaN's bits could be changed on the way).
        if let Drawn::Container(_, rows, columns) = value {
            w.u32(*rows);
            w.u32(*columns);
            continue;
        }
        let number = match value {
            Drawn::Empty | Drawn::Container(..) => 0.0,
            Drawn::Number(n) | Drawn::Date(n) | Drawn::Time(n) | Drawn::DateTime(n) | Drawn::Duration(n) => *n,
            Drawn::Text(text) => f64::from(w.text_number(text)),
            Drawn::Boolean(b) => f64::from(u8::from(*b)),
            Drawn::Error(kind) => f64::from(error_byte(*kind)),
        };
        w.f64(number);
    }
    if let Some(styles) = &window.styles {
        w.align();
        for &style in styles {
            w.u32(style);
        }
    }
    if let Some(flags) = &window.flags {
        w.align();
        w.bytes(flags);
    }
    if let Some(validations) = &window.validations {
        w.align();
        for &validation in validations {
            w.u32(validation);
        }
    }
    // After the lanes, the reasons errors give.
    w.count(window.reasons.len());
    for (index, reason) in &window.reasons {
        w.u32(*index);
        write_reason(w, Some(reason), keys)?;
    }
    Ok(())
}

/// Reads a window's answer (R112).
pub(crate) fn read_window(r: &mut ByteReader<'_>, keys: &mut KeyTable<'_>) -> Result<Window, EngineError> {
    let mut window = Window {
        rows: r.u32()?,
        columns: r.u32()?,
        row_sizes: read_lines(r)?,
        column_sizes: read_lines(r)?,
        fields: read_fields(r)?,
        ..Window::default()
    };
    // Each filled cell is at least 4 + 1 + 8 bytes.
    let filled = r.count(13)?;
    let lanes = r.u8()?;
    if lanes & !lane::ALL != 0 {
        return Err(malformed());
    }
    r.skip_to_line()?;
    for _ in 0..filled {
        window.positions.push(r.u32()?);
    }
    r.skip_to_line()?;
    let kinds = r.bytes(filled)?.to_vec();
    r.skip_to_line()?;
    for kind_byte in kinds {
        if matches!(kind_byte, kind::OBJECT | kind::LIST | kind::ARRAY | kind::TABLE) {
            let (rows, columns) = (r.u32()?, r.u32()?);
            window.values.push(Drawn::Container(kind_byte, rows, columns));
            continue;
        }
        let n = r.f64()?;
        let whole = || -> Result<u32, EngineError> {
            if n.fract() == 0.0 && (0.0..=f64::from(u32::MAX)).contains(&n) {
                Ok(n as u32)
            } else {
                Err(malformed())
            }
        };
        window.values.push(match kind_byte {
            kind::EMPTY => Drawn::Empty,
            kind::NUMBER => Drawn::Number(n),
            kind::TEXT => {
                let text = r.texts().get(whole()? as usize).ok_or_else(malformed)?;
                Drawn::Text(text.to_string())
            }
            kind::BOOLEAN => Drawn::Boolean(whole()? != 0),
            kind::DATE => Drawn::Date(n),
            kind::TIME => Drawn::Time(n),
            kind::DATETIME => Drawn::DateTime(n),
            kind::DURATION => Drawn::Duration(n),
            kind::ERROR => {
                let byte = u8::try_from(whole()?).map_err(|_| malformed())?;
                Drawn::Error(error_of(byte).ok_or_else(malformed)?)
            }
            _ => return Err(malformed()),
        });
    }
    if lanes & lane::STYLES != 0 {
        r.skip_to_line()?;
        let mut styles = Vec::with_capacity(filled);
        for _ in 0..filled {
            styles.push(r.u32()?);
        }
        window.styles = Some(styles);
    }
    if lanes & lane::FLAGS != 0 {
        r.skip_to_line()?;
        window.flags = Some(r.bytes(filled)?.to_vec());
    }
    if lanes & lane::VALIDATIONS != 0 {
        r.skip_to_line()?;
        let mut validations = Vec::with_capacity(filled);
        for _ in 0..filled {
            validations.push(r.u32()?);
        }
        window.validations = Some(validations);
    }
    // Each is at least its place and a reason's first byte.
    for _ in 0..r.count(5)? {
        let index = r.u32()?;
        if index as usize >= filled {
            return Err(malformed());
        }
        let reason = read_reason(r, keys)?.ok_or_else(malformed)?;
        window.reasons.push((index, reason));
    }
    Ok(window)
}

/// The most cells one window covers (gate 7): 1,048,576, so a styled row
/// or column can't fill millions of cells. A bigger one answers
/// `out_of_range`.
pub(crate) const MAX_WINDOW: u64 = 1 << 20;

/// A List item or Array element with something of its own to draw: a
/// value, a style, or a validation (R139, as a Table cell).
fn holds(slot: &Slot) -> bool {
    !slot.is_blank() || slot.style.is_some() || slot.validation.is_some()
}

/// Where one cell of a window is: its line and column in the data, and its
/// address.
struct Seat {
    row: u32,
    column: u32,
    at: Address,
}

impl Document {
    /// Answers a window (R112): over a Grid, a Table, a List or an Array
    /// (R139). Any other value answers `invalid_reference`.
    pub(crate) fn window(&self, ask: &WindowAsk) -> Result<Window, EngineError> {
        let block = self.block(ask.block).ok_or(EngineError::MissingBlock)?;
        let ((r0, r1), (c0, c1)) = (ask.rows, ask.columns);
        if r1 < r0 || c1 < c0 {
            return Err(EngineError::OutOfRange);
        }
        let width = u64::from(c1 - c0) + 1;
        if (u64::from(r1 - r0) + 1).saturating_mul(width) > MAX_WINDOW {
            return Err(EngineError::OutOfRange);
        }
        let data_key = self.keys.id(DATA).ok_or(EngineError::MissingProperty)?;
        let data = Address::block(ask.block).then(Step::Key(data_key));
        let anchors: BTreeSet<Address> = self
            .comments
            .values()
            .map(|comment| comment.anchor.target.clone())
            .filter(|target| target.root == Root::Block(ask.block))
            .collect();
        let mut window = Window::default();
        let mut seats = Vec::new();
        match block.get(DATA).and_then(Slot::value) {
            Some(Value::Grid(grid)) => {
                if r1 >= GRID_ROWS || c1 >= GRID_COLUMNS {
                    return Err(EngineError::OutOfRange);
                }
                let mut cells: BTreeSet<(u32, u32)> =
                    grid.range(r0..r1 + 1, c0..c1 + 1).map(|(cell, _)| cell).collect();
                let (mut rows, mut columns) = (0, 0);
                for ((row, column), _) in grid.cells() {
                    rows = rows.max(row + 1);
                    columns = columns.max(column + 1);
                }
                if let Some(spills) = self.calc.spills.get(&data) {
                    for spill in spills.values().filter(|spill| spill.placed) {
                        let area = spill.area;
                        rows = rows.max(area.rows.1 + 1);
                        columns = columns.max(area.columns.1 + 1);
                        for row in area.rows.0.max(r0)..=area.rows.1.min(r1) {
                            for column in area.columns.0.max(c0)..=area.columns.1.min(c1) {
                                cells.insert((row, column));
                            }
                        }
                    }
                }
                for (row, _) in grid.row_styles().filter(|&(row, _)| (r0..=r1).contains(&row)) {
                    cells.extend((c0..=c1).map(|column| (row, column)));
                }
                for (column, _) in grid.column_styles().filter(|&(column, _)| (c0..=c1).contains(&column)) {
                    cells.extend((r0..=r1).map(|row| (row, column)));
                }
                // R146: a line's validation shows on its empty cells too.
                for (row, _) in grid.row_validations().filter(|&(row, _)| (r0..=r1).contains(&row)) {
                    cells.extend((c0..=c1).map(|column| (row, column)));
                }
                for (column, _) in grid
                    .column_validations()
                    .filter(|&(column, _)| (c0..=c1).contains(&column))
                {
                    cells.extend((r0..=r1).map(|row| (row, column)));
                }
                for anchor in &anchors {
                    if let Some((Step::Cell(row, column), path)) = anchor.path.split_last()
                        && path == data.path.as_slice()
                        && (r0..=r1).contains(row)
                        && (c0..=c1).contains(column)
                    {
                        cells.insert((*row, *column));
                    }
                }
                window.rows = rows;
                window.columns = columns;
                window.row_sizes = grid.row_sizes().filter(|(row, _)| (r0..=r1).contains(row)).collect();
                window.column_sizes = grid
                    .column_sizes()
                    .filter(|(column, _)| (c0..=c1).contains(column))
                    .collect();
                // Reading order: row by row.
                let mut ordered: Vec<(u32, u32)> = cells.into_iter().collect();
                ordered.sort_unstable();
                for (row, column) in ordered {
                    let at = data.clone().then(Step::Cell(row, column));
                    seats.push(Seat { row, column, at });
                }
            }
            Some(Value::Table(table)) => {
                window.rows = table.row_count() as u32;
                window.columns = table.fields().len() as u32;
                let fields = table.fields();
                let shown = |index: u32| fields.get(index as usize);
                for column in c0..=c1.min(window.columns.saturating_sub(1)) {
                    let Some(field) = shown(column) else { break };
                    window.fields.push((field.id, field.name.to_string()));
                    if let Some(units) = table.field_width(field.id) {
                        window.column_sizes.push((column, units));
                    }
                }
                let last_row = r1.min(window.rows.saturating_sub(1));
                for row in r0..=last_row {
                    if row >= window.rows {
                        break;
                    }
                    if let Some(units) = table.row_height(row as usize) {
                        window.row_sizes.push((row, units));
                    }
                    for (column, &(field, _)) in (c0..).zip(&window.fields) {
                        let at = data.clone().then(Step::Field(field, row));
                        let styled = table.row_style(row as usize).is_some()
                            || table.field_style(field).is_some()
                            || table.field_validation(field).is_some();
                        let stored = table
                            .get(row as usize, field)
                            .is_some_and(|slot| !slot.is_blank() || slot.style.is_some() || slot.validation.is_some());
                        if styled || stored || anchors.contains(&at) {
                            seats.push(Seat { row, column, at });
                        }
                    }
                }
            }
            Some(Value::List(list)) => {
                // R139: one column; item n is row n. Cut to the edge.
                window.rows = count(list.len());
                window.columns = 1;
                if c0 == 0 {
                    for row in r0..=r1.min(window.rows.saturating_sub(1)) {
                        if row >= window.rows {
                            break;
                        }
                        let at = data.clone().then(Step::Item(row));
                        if list.get(row as usize).is_some_and(holds) || anchors.contains(&at) {
                            seats.push(Seat { row, column: 0, at });
                        }
                    }
                }
            }
            Some(Value::Array(array)) => {
                // R139: its rows and columns, cut to the edge.
                window.rows = count(array.rows());
                window.columns = count(array.columns());
                let mut cells: BTreeSet<(u32, u32)> = array
                    .filled_cells()
                    .filter(|(_, slot)| holds(slot))
                    .map(|((row, column), _)| (count(row), count(column)))
                    .collect();
                let (last_row, last_column) = (window.rows.saturating_sub(1), window.columns.saturating_sub(1));
                let in_rows = |row: u32| row <= last_row && (r0..=r1).contains(&row);
                let in_columns = |column: u32| column <= last_column && (c0..=c1).contains(&column);
                cells.retain(|&(row, column)| in_rows(row) && in_columns(column));
                for (row, _) in array.row_styles() {
                    let row = count(row);
                    if in_rows(row) {
                        cells.extend((c0..=c1.min(last_column)).map(|column| (row, column)));
                    }
                }
                for (column, _) in array.column_styles() {
                    let column = count(column);
                    if in_columns(column) {
                        cells.extend((r0..=r1.min(last_row)).map(|row| (row, column)));
                    }
                }
                for anchor in &anchors {
                    if let Some((Step::Element(row, column), path)) = anchor.path.split_last()
                        && path == data.path.as_slice()
                        && in_rows(*row)
                        && in_columns(*column)
                    {
                        cells.insert((*row, *column));
                    }
                }
                for (row, column) in cells {
                    let at = data.clone().then(Step::Element(row, column));
                    seats.push(Seat { row, column, at });
                }
            }
            // R139: nothing in rows to draw (closes ).
            Some(_) => return Err(EngineError::InvalidReference),
            None => return Err(EngineError::MissingProperty),
        }
        let wants = |bit: u8| ask.lanes & bit != 0;
        let mut styles = wants(lane::STYLES).then(Vec::new);
        let mut flags = wants(lane::FLAGS).then(Vec::new);
        let mut validations = wants(lane::VALIDATIONS).then(Vec::new);
        let holder = block.get(DATA).and_then(Slot::value);
        for seat in seats {
            window
                .positions
                .push(((u64::from(seat.row - r0)) * width + u64::from(seat.column - c0)) as u32);
            let computed = self.result(&seat.at).ok();
            if let Some(Value::Error(error)) = computed.as_ref().map(|c| &c.value)
                && let Some(reason) = &error.reason
            {
                window.reasons.push((window.values.len() as u32, (**reason).clone()));
            }
            window
                .values
                .push(computed.as_ref().map_or(Drawn::Empty, |c| Drawn::of(&c.value)));
            if let Some(styles) = &mut styles {
                styles.push(self.shown_style(&seat.at).ok().flatten().map_or(0, |id| id.0));
            }
            let slot = match self.reach(&seat.at) {
                Ok(crate::reach::Reached::Slot(slot)) => Some(slot),
                _ => None,
            };
            // R146: the validation that applies, the cell's own or its
            // lines' or field's. Only a cell with one is checked.
            let shown = slot.and_then(|slot| slot.validation).or_else(|| {
                let step = seat.at.path.last()?;
                crate::line_validations::line_in(holder?, step)
            });
            if let Some(flags) = &mut flags {
                let mut bits = 0;
                if computed.as_ref().is_some_and(|c| c.stale) {
                    bits |= flag::STALE;
                }
                if shown.is_some() && matches!(self.check(&seat.at), Ok(Some(checked)) if checked.passes == Some(false))
                {
                    bits |= flag::FAILS_VALIDATION;
                }
                if self
                    .calc
                    .spill_over(&data, seat.row, seat.column)
                    .is_some_and(|(anchor, _)| anchor != (seat.row, seat.column))
                {
                    bits |= flag::UNDER_SPILL;
                }
                if anchors.contains(&seat.at) {
                    bits |= flag::HAS_COMMENT;
                }
                if slot.is_some_and(|slot| slot.compiled().is_some()) {
                    bits |= flag::FORMULA;
                }
                flags.push(bits);
            }
            if let Some(validations) = &mut validations {
                validations.push(shown.map_or(0, |id| id.0));
            }
        }
        window.styles = styles;
        window.flags = flags;
        window.validations = validations;
        Ok(window)
    }
}
