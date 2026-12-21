//! R20, R23: Array, a rectangle of slots that can have gaps.

use std::collections::BTreeMap;

use crate::depth_count::DepthCount;
use crate::error::EngineError;
use crate::limits::{ARRAY_ELEMENTS, GRID_COLUMNS, GRID_ROWS};
use crate::slot::{Slot, StyleId, check_nested};

/// A rectangle of slots (R20). A gap is an Empty slot. Elements can be any kind
/// but a Grid, and each can hold a formula (R23). Positions here count from 0;
/// display text counts from 1 (R44).
///
/// Only filled elements are stored (R20), so a large empty Array
/// costs nothing. An element whose record holds nothing (Empty, no style, no
/// validation) is a gap and is not stored.
#[derive(Clone)]
pub struct Array {
    rows: u32,
    columns: u32,
    cells: BTreeMap<(u32, u32), Slot>,
    /// The stored cells by depth, so an overwrite never recounts.
    depths: DepthCount,
    depth: usize,
    /// What a gap reads as.
    blank: Slot,
    /// Row and column styles by position (R62). Arrays have no sizes (R64).
    row_styles: BTreeMap<u32, StyleId>,
    column_styles: BTreeMap<u32, StyleId>,
}

impl Array {
    /// An array of the given size, every element Empty. Rows and columns up to
    /// a Grid's, and no more than 1,048,576 elements in all (R20, R90); anything
    /// larger is refused with `out_of_range`. Nothing is allocated per element.
    /// Whether an Array of this size can be made.
    pub(crate) fn fits(rows: usize, columns: usize) -> bool {
        rows <= GRID_ROWS as usize
            && columns <= GRID_COLUMNS as usize
            && rows.checked_mul(columns).is_some_and(|count| count <= ARRAY_ELEMENTS)
    }

    /// An Array of this size with every cell empty. Refuses a size past the Array limit.
    pub fn new(rows: usize, columns: usize) -> Result<Array, EngineError> {
        if !Array::fits(rows, columns) {
            return Err(EngineError::OutOfRange);
        }
        Ok(Array {
            rows: rows as u32,
            columns: columns as u32,
            cells: BTreeMap::new(),
            depths: DepthCount::default(),
            depth: 1,
            blank: Slot::empty(),
            row_styles: BTreeMap::new(),
            column_styles: BTreeMap::new(),
        })
    }

    /// An array from rows of slots. Rows of different lengths answer
    /// `invalid_shape` (R20).
    pub fn from_rows(rows: Vec<Vec<Slot>>) -> Result<Array, EngineError> {
        let columns = rows.first().map_or(0, Vec::len);
        if rows.iter().any(|slots| slots.len() != columns) {
            return Err(EngineError::InvalidShape);
        }
        let mut array = Array::new(rows.len(), columns)?;
        for (row, slots) in rows.into_iter().enumerate() {
            for (column, slot) in slots.into_iter().enumerate() {
                array.set(row, column, slot)?;
            }
        }
        Ok(array)
    }

    /// Replaces an element and hands back the old record (R31).
    pub fn set(&mut self, row: usize, column: usize, slot: Slot) -> Result<Slot, EngineError> {
        check_nested(&slot)?;
        let Some(at) = self.position(row, column) else {
            return Err(EngineError::OutOfRange);
        };
        let old = if slot.is_blank() {
            self.cells.remove(&at)
        } else {
            self.depths.add(slot.depth());
            self.cells.insert(at, slot)
        };
        if let Some(old) = &old {
            self.depths.remove(old.depth());
        }
        self.depth = self.depths.depth();
        Ok(old.unwrap_or_else(Slot::empty))
    }

    /// The element at a position: a gap reads as an Empty slot. `None` outside
    /// the array.
    pub fn get(&self, row: usize, column: usize) -> Option<&Slot> {
        let at = self.position(row, column)?;
        Some(self.cells.get(&at).unwrap_or(&self.blank))
    }

    /// How many rows the Array has.
    pub fn rows(&self) -> usize {
        self.rows as usize
    }

    /// How many columns the Array has.
    pub fn columns(&self) -> usize {
        self.columns as usize
    }

    /// How many elements are stored: the filled ones.
    pub fn filled(&self) -> usize {
        self.cells.len()
    }

    /// The filled elements, by row then column.
    pub fn filled_cells(&self) -> impl Iterator<Item = ((usize, usize), &Slot)> {
        self.cells
            .iter()
            .map(|(&(row, column), slot)| ((row as usize, column as usize), slot))
    }

    /// The rows that have a style (R62), in order.
    pub fn row_styles(&self) -> impl Iterator<Item = (usize, StyleId)> + '_ {
        self.row_styles.iter().map(|(&row, &style)| (row as usize, style))
    }

    /// The columns that have a style (R62), in order.
    pub fn column_styles(&self) -> impl Iterator<Item = (usize, StyleId)> + '_ {
        self.column_styles
            .iter()
            .map(|(&column, &style)| (column as usize, style))
    }

    /// How deep the Array nests: 1 when no cell holds a container (R134).
    pub fn depth(&self) -> usize {
        self.depth
    }

    /// A row's style (R62).
    pub fn row_style(&self, row: usize) -> Option<StyleId> {
        self.row_styles.get(&u32::try_from(row).ok()?).copied()
    }

    /// A column's style (R62).
    pub fn column_style(&self, column: usize) -> Option<StyleId> {
        self.column_styles.get(&u32::try_from(column).ok()?).copied()
    }

    /// Sets or clears a row's style (R62) and hands back the old one.
    pub(crate) fn set_row_style(&mut self, row: usize, style: Option<StyleId>) -> Result<Option<StyleId>, EngineError> {
        if row >= self.rows() {
            return Err(EngineError::OutOfRange);
        }
        Ok(set_line(&mut self.row_styles, row as u32, style))
    }

    /// Sets or clears a column's style (R62) and hands back the old one.
    pub(crate) fn set_column_style(
        &mut self,
        column: usize,
        style: Option<StyleId>,
    ) -> Result<Option<StyleId>, EngineError> {
        if column >= self.columns() {
            return Err(EngineError::OutOfRange);
        }
        Ok(set_line(&mut self.column_styles, column as u32, style))
    }

    fn position(&self, row: usize, column: usize) -> Option<(u32, u32)> {
        (row < self.rows as usize && column < self.columns as usize).then_some((row as u32, column as u32))
    }
}

/// Written out by hand so the depth counts stay out of it: they are worked
/// out from the cells, and descriptions (golden files) name only what is
/// stored.
impl std::fmt::Debug for Array {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Array")
            .field("rows", &self.rows)
            .field("columns", &self.columns)
            .field("cells", &self.cells)
            .field("depth", &self.depth)
            .field("blank", &self.blank)
            .field("row_styles", &self.row_styles)
            .field("column_styles", &self.column_styles)
            .finish()
    }
}

fn set_line(lines: &mut BTreeMap<u32, StyleId>, line: u32, style: Option<StyleId>) -> Option<StyleId> {
    match style {
        Some(style) => lines.insert(line, style),
        None => lines.remove(&line),
    }
}
