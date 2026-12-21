//! R204: `fill`, a rectangle of cells continued in one direction, as a
//! drag of the fill handle does. The source is read as
//! `copy_cells` reads it and the filled cells are written as it writes
//! them (R149), so a fill works in a Grid, a Table, a List or an Array.

use crate::copy::Copied;
use crate::document::{BlockId, Document};
use crate::error::EngineError;
use crate::fill_series::{FillMode, Series};
use crate::slot::Slot;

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
        let mut held: Vec<Option<Slot>> = vec![None; (length * lines) as usize];
        for ((row, column), slot) in source.cells {
            let (along, across) = if down { (row, column) } else { (column, row) };
            held[(across * length + along) as usize] = Some(slot);
        }
        let mut cells = Vec::new();
        for (across, line) in held.chunks(length as usize).enumerate() {
            let series = Series::new(line.to_vec(), mode);
            for step in 0..count {
                // The source's first cell is 0: after it from `length` on,
                // before it from -1 down.
                let position = if back {
                    i64::from(step) - i64::from(count)
                } else {
                    i64::from(length) + i64::from(step)
                };
                if let Some(slot) = series.at(position) {
                    let across = across as u32;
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
}
