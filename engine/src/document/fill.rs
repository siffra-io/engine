//! R204: `fill`, a rectangle of cells continued in one direction, as a
//! drag of the fill handle does. The source is read as
//! `copy_cells` reads it and the filled cells are written as it writes
//! them (R149), so a fill works in a Grid, a Table, a List or an Array.

use std::collections::BTreeMap;

use crate::copy::{Copied, DataKind, inside_grid};
use crate::document::{BlockId, DATA, Document};
use crate::error::EngineError;
use crate::fill_series::{FillMode, Series};
use crate::slot::Slot;
use crate::value::Value;

/// Where a fill goes from its source (R204).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FillTo {
    /// Toward higher rows.
    Down,
    /// Toward lower rows.
    Up,
    /// Toward higher columns.
    Right,
    /// Toward lower columns.
    Left,
}

impl Document {
    /// R204: fills `count` rows below or above the source rectangle, or
    /// `count` columns right or left of it. Each column of the source (each
    /// row, for a fill right or left) is continued on its own. Positions
    /// count from 0, as `copy_cells` takes them.
    pub(crate) fn fill(
        &mut self,
        block: BlockId,
        rows: (u32, u32),
        columns: (u32, u32),
        to: FillTo,
        count: u32,
        mode: FillMode,
    ) -> Result<(), EngineError> {
        let rows = (rows.0.min(rows.1), rows.0.max(rows.1));
        let columns = (columns.0.min(columns.1), columns.0.max(columns.1));
        let source = self.copied(block, rows, columns)?;
        if count == 0 {
            return Ok(());
        }
        let down = matches!(to, FillTo::Down | FillTo::Up);
        let back = matches!(to, FillTo::Up | FillTo::Left);
        // Along the fill: the source's length. Across it: its lines.
        let (length, lines) = if down {
            (source.height, source.width)
        } else {
            (source.width, source.height)
        };
        let first = if down { rows } else { columns };
        let start = if back {
            first.0.checked_sub(count).ok_or(EngineError::OutOfRange)?
        } else {
            first.1.checked_add(1).ok_or(EngineError::OutOfRange)?
        };
        // Before any cell is written out: a count can ask for more rows than
        // there is memory for.
        let count = self.fill_count(
            block,
            if down { (start, columns.0) } else { (rows.0, start) },
            count,
            lines,
            down,
        )?;
        // Only the lines that hold something: a blank one goes on blank.
        let mut held: BTreeMap<u32, Vec<Option<Slot>>> = BTreeMap::new();
        for ((row, column), slot) in source.cells {
            let (along, across) = if down { (row, column) } else { (column, row) };
            held.entry(across).or_insert_with(|| vec![None; length as usize])[along as usize] = Some(slot);
        }
        let mut cells = Vec::new();
        for (across, line) in held {
            let series = Series::new(line, mode);
            for step in 0..count {
                // The source's first cell is 0: after it from `length` on,
                // before it from -1 down.
                let position = if back {
                    i64::from(step) - i64::from(count)
                } else {
                    i64::from(length) + i64::from(step)
                };
                if let Some(slot) = series.at(position) {
                    cells.push((if down { (step, across) } else { (across, step) }, slot));
                }
            }
        }
        let filled = Copied {
            cells,
            height: if down { count } else { lines },
            width: if down { lines } else { count },
            names: source.names,
        };
        let at = if down { (start, columns.0) } else { (rows.0, start) };
        self.paste(block, at, &filled)
    }

    /// How many lines a fill writes from its top left target cell, or
    /// `out_of_range` for one that doesn't fit (R246): past a Grid's edge, sideways
    /// in a List, or past a Grid's last row in a Table or a List, which have
    /// no last row of their own. An Array takes what fits (R149).
    fn fill_count(
        &self,
        block: BlockId,
        at: (u32, u32),
        count: u32,
        lines: u32,
        down: bool,
    ) -> Result<u32, EngineError> {
        let kind = self.body(block)?;
        if kind == DataKind::Array {
            let data = self
                .block(block)
                .and_then(|block| block.get(DATA))
                .and_then(Slot::value);
            let Some(Value::Array(array)) = data else {
                return Err(EngineError::InvalidReference);
            };
            let room = if down {
                (array.rows() as u32).checked_sub(at.0)
            } else {
                (array.columns() as u32).checked_sub(at.1)
            };
            return match room {
                None | Some(0) => Err(EngineError::OutOfRange),
                Some(room) => Ok(count.min(room)),
            };
        }
        let span = if down {
            (count - 1, lines - 1)
        } else {
            (lines - 1, count - 1)
        };
        if !inside_grid(at.0, at.1, span) || (kind == DataKind::List && !down) {
            return Err(EngineError::OutOfRange);
        }
        Ok(count)
    }
}
