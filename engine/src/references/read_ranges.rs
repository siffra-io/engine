//! R44, R57, R85: reading a range, its cells one by one or as one value.

use crate::address::{Address, Step};
use crate::array::Array;
use crate::document::Document;
use crate::error::EngineError;
use crate::formula::RangePart;
use crate::graph::Rect;
use crate::kinds::ErrorKind;
use crate::list::List;
use crate::read::{Context, Here, RangeSize};
use crate::slot::{Input, Slot};
use crate::table::FieldId;
use crate::value::Value;

/// Whether a range names positions that exist, without reading their slots.
pub(crate) fn range_fits(value: &Value, part: &RangePart, area: Rect) -> bool {
    let fits = |last: u32, count: usize| (last as usize) < count;
    match (part, value) {
        (RangePart::Cells { .. }, Value::Grid(_)) => {
            area.rows.1 < crate::limits::GRID_ROWS && area.columns.1 < crate::limits::GRID_COLUMNS
        }
        (RangePart::Items(_, last), Value::List(list)) => fits(*last, list.len()),
        (RangePart::Items(..) | RangePart::Elements(..), Value::Array(array)) => {
            let last_column = if matches!(part, RangePart::Items(..)) {
                (array.columns() as u32).saturating_sub(1)
            } else {
                area.columns.1
            };
            fits(area.rows.1, array.rows()) && fits(last_column, array.columns())
        }
        (RangePart::Rows(field, rows), Value::Table(table)) => {
            table.fields().iter().any(|f| f.id == *field) && rows.is_none_or(|(_, last)| fits(last, table.row_count()))
        }
        (RangePart::Fields(_, _, rows) | RangePart::List(_, rows), Value::Table(table)) => {
            table.covered(part).is_some() && rows.is_none_or(|(_, last)| fits(last, table.row_count()))
        }
        _ => false,
    }
}

impl Document {
    /// R235: the fields a range of fields covers in the Table at `container`
    /// now, leftmost first. `None` when an end is gone or no Table is there.
    pub(crate) fn fields_between(&self, container: &Address, a: FieldId, b: FieldId) -> Option<Vec<FieldId>> {
        self.fields_covered(container, &RangePart::Fields(a, b, None))
    }

    /// R235, R236: the fields a range or a list of fields covers in the
    /// Table at `container` now. `None` when a named field is gone, no
    /// Table is there, or the part is neither.
    pub(crate) fn fields_covered(&self, container: &Address, part: &RangePart) -> Option<Vec<FieldId>> {
        match self.walk(container) {
            Ok(Here::Value(Value::Table(table))) => table.covered(part),
            _ => None,
        }
    }

    /// Visits every stored or spilled value of a range: row and column from
    /// the range's first position, and the value. Answers the range's size,
    /// or the error it reads as when it doesn't fit its value (R57).
    pub(crate) fn range_cells(
        &self,
        container: &Address,
        part: &RangePart,
        area: Rect,
        visit: &mut dyn FnMut(u32, u32, &Value) -> Result<(), EngineError>,
    ) -> Result<Result<RangeSize, ErrorKind>, EngineError> {
        let here = match self.walk(container) {
            Ok(Here::Value(value)) => value,
            Ok(_) => return Ok(Err(ErrorKind::Ref)),
            Err(EngineError::Cycle) => return Ok(Err(ErrorKind::Cycle)),
            Err(error @ (EngineError::Unspecified(_) | EngineError::NotBuilt(_))) => return Err(error),
            Err(_) => return Ok(Err(ErrorKind::Ref)),
        };
        if !range_fits(here, part, area) {
            return Ok(Err(ErrorKind::Ref));
        }
        match (part, here) {
            (RangePart::Cells { .. }, Value::Grid(grid)) => {
                let (rows, columns) = (area.rows.0..area.rows.1 + 1, area.columns.0..area.columns.1 + 1);
                let spills = self.calc.spills.get(container).filter(|spills| !spills.is_empty());
                for ((row, column), slot) in grid.range(rows, columns) {
                    // A drawn spill's own cell reads as its first
                    // element, what the cell shows, with the spill below.
                    if spills.is_some_and(|spills| spills.get(&(row, column)).is_some_and(|spill| spill.placed)) {
                        continue;
                    }
                    match &slot.input {
                        // Most cells hold a literal: read it in place, without
                        // an address or a copy.
                        Input::Value(value @ (Value::Empty | Value::Literal(_) | Value::Error(_))) => {
                            visit(row - area.rows.0, column - area.columns.0, value)?;
                        }
                        _ => {
                            let value = self.slot_value(slot, &container.clone().then(Step::Cell(row, column)))?;
                            visit(row - area.rows.0, column - area.columns.0, &value)?;
                        }
                    }
                }
                for (anchor, spill) in self.calc.spills_meeting(container, &area) {
                    let anchor_at = container.clone().then(Step::Cell(anchor.0, anchor.1));
                    let Some(Ok(value)) = self.calc.results.get(&anchor_at) else {
                        continue;
                    };
                    for row in spill.rows.0.max(area.rows.0)..=spill.rows.1.min(area.rows.1) {
                        for column in spill.columns.0.max(area.columns.0)..=spill.columns.1.min(area.columns.1) {
                            let (down, across) = ((row - anchor.0) as usize, (column - anchor.1) as usize);
                            let element = match value {
                                Value::Array(array) => array.get(down, across).and_then(Slot::value),
                                Value::List(list) => list.get(down).and_then(Slot::value),
                                _ => None,
                            };
                            if let Some(element) = element {
                                visit(row - area.rows.0, column - area.columns.0, element)?;
                            }
                        }
                    }
                }
                Ok(Ok(RangeSize::Rect(
                    area.rows.1 - area.rows.0 + 1,
                    area.columns.1 - area.columns.0 + 1,
                )))
            }
            (RangePart::Items(a, b), Value::List(list)) => {
                for index in *a..=*b {
                    let at = container.clone().then(Step::Item(index));
                    let value = self.slot_value(list.get(index as usize).ok_or(EngineError::OutOfRange)?, &at)?;
                    visit(index - a, 0, &value)?;
                }
                Ok(Ok(RangeSize::Items(b - a + 1)))
            }
            (RangePart::Items(..) | RangePart::Elements(..), Value::Array(array)) => {
                let columns = if matches!(part, RangePart::Items(..)) {
                    (0, (array.columns() as u32).saturating_sub(1))
                } else {
                    area.columns
                };
                for ((row, column), slot) in array.filled_cells() {
                    let (row, column) = (row as u32, column as u32);
                    if (area.rows.0..=area.rows.1).contains(&row) && (columns.0..=columns.1).contains(&column) {
                        let at = container.clone().then(Step::Element(row, column));
                        let value = self.slot_value(slot, &at)?;
                        visit(row - area.rows.0, column - columns.0, &value)?;
                    }
                }
                Ok(Ok(RangeSize::Rect(
                    area.rows.1 - area.rows.0 + 1,
                    columns.1 - columns.0 + 1,
                )))
            }
            (RangePart::Rows(field, rows), Value::Table(table)) => {
                let (first, last) = match rows {
                    Some((a, b)) => (*a, *b + 1),
                    None => (0, table.row_count() as u32),
                };
                for row in first..last {
                    if let Some(slot) = table.get(row as usize, *field) {
                        let at = container.clone().then(Step::Field(*field, row));
                        let value = self.slot_value(slot, &at)?;
                        visit(row - first, 0, &value)?;
                    }
                }
                Ok(Ok(RangeSize::Rect(last - first, 1)))
            }
            // R235, R236: the fields between the two ends, or the fields
            // listed, side by side. A deleted one is `#REF!` (R140).
            (RangePart::Fields(_, _, rows) | RangePart::List(_, rows), Value::Table(table)) => {
                let Some(fields) = table.covered(part) else {
                    return Ok(Err(ErrorKind::Ref));
                };
                let (first, last) = match rows {
                    Some((a, b)) => (*a, *b + 1),
                    None => (0, table.row_count() as u32),
                };
                if last as usize > table.row_count() {
                    return Ok(Err(ErrorKind::Ref));
                }
                for row in first..last {
                    for (column, field) in fields.iter().copied().enumerate() {
                        if let Some(slot) = table.get(row as usize, field) {
                            let at = container.clone().then(Step::Field(field, row));
                            let value = self.slot_value(slot, &at)?;
                            visit(row - first, column as u32, &value)?;
                        }
                    }
                }
                Ok(Ok(RangeSize::Rect(last - first, fields.len() as u32)))
            }
            _ => Ok(Err(ErrorKind::Ref)),
        }
    }

    /// A range's value (R55): a Grid range, an Array's rows or block, or a
    /// Table field's rows is an Array; a List's items are a List.
    pub(crate) fn range_value(
        &self,
        container: &Address,
        part: &RangePart,
        area: Rect,
        ctx: Context<'_>,
    ) -> Result<Value, EngineError> {
        let mut cells: Vec<(u32, u32, Value)> = Vec::new();
        let size = self.range_cells(container, part, area, &mut |row, column, value| {
            cells.push((row, column, value.clone()));
            Ok(())
        })?;
        Ok(match size {
            Err(kind) => Value::error_at(kind, ctx.at),
            Ok(RangeSize::Items(_)) => {
                // R26: blank items stay, as Empty.
                Value::from(List::from_slots(
                    cells.into_iter().map(|(_, _, value)| Slot::new(value)),
                )?)
            }
            Ok(RangeSize::Rect(rows, columns)) => {
                let mut array = Array::new(rows as usize, columns as usize)?;
                for (row, column, value) in cells {
                    array.set(row as usize, column as usize, Slot::new(value))?;
                }
                Value::from(array)
            }
        })
    }
}
