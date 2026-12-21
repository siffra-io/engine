//! R102, R104: reading a sealed record's slots, Objects and values back.

use crate::array::Array;
use crate::error::EngineError;
use crate::filters::{FilterOp, RowFilter};
use crate::grid::Grid;
use crate::kinds::ErrorKind;
use crate::lines::Axis;
use crate::list::List;
use crate::object::Object;
use crate::shared::Shared;
use crate::slot::{Input, Slot, StyleId, ValidationId};
use crate::table::{Field, FieldId, Table};
use crate::value::{ErrorValue, Literal, Value};
use crate::wire::seal::SEAL_DEPTH;
use crate::wire::unseal::{Opened, Unsealer};
use std::collections::BTreeMap;

impl Unsealer<'_> {
    pub(super) fn deeper(depth: usize) -> Opened<usize> {
        if depth > SEAL_DEPTH {
            Err(EngineError::RecordMismatch)
        } else {
            Ok(depth + 1)
        }
    }

    pub(super) fn slot(&mut self, depth: usize) -> Opened<Slot> {
        let depth = Self::deeper(depth)?;
        let input = match self.u8()? {
            0 => Input::Value(self.value(depth)?),
            1 => {
                let node = self.node(depth)?;
                Input::Formula(self.doc.intern(node))
            }
            _ => return Err(EngineError::RecordMismatch),
        };
        Ok(Slot {
            input,
            style: self.option_u32()?.map(StyleId),
            validation: self.option_u32()?.map(ValidationId),
        })
    }

    pub(super) fn object(&mut self, depth: usize) -> Opened<Object> {
        let mut object = Object::new();
        for _ in 0..self.count()? {
            let key = self.text()?;
            let slot = self.slot(depth)?;
            object.insert(&key, slot)?;
        }
        Ok(object)
    }

    fn lines(&mut self) -> Opened<Vec<(u32, u32)>> {
        let mut lines = Vec::new();
        for _ in 0..self.count()? {
            lines.push((self.u32()?, self.u32()?));
        }
        Ok(lines)
    }

    fn value(&mut self, depth: usize) -> Opened<Value> {
        let depth = Self::deeper(depth)?;
        let wrong = EngineError::RecordMismatch;
        Ok(match self.u8()? {
            0 => Value::Empty,
            1 => Value::Literal(Literal::Text(self.text()?)),
            2 => Value::boolean(self.bool()?),
            3 => Value::Literal(Literal::Number(self.f64()?)),
            4 => Value::Literal(Literal::Date(self.f64()?)),
            5 => Value::Literal(Literal::Time(self.f64()?)),
            6 => Value::Literal(Literal::DateTime(self.f64()?)),
            7 => Value::Literal(Literal::Duration(self.f64()?)),
            8 => {
                let kind = self.error_kind()?;
                let origin = if self.present()? { Some(self.address()?) } else { None };
                let mut addresses = Vec::new();
                for _ in 0..self.count()? {
                    addresses.push(self.address()?);
                }
                Value::Error(Shared::new(ErrorValue {
                    kind,
                    origin,
                    addresses: Shared::from(addresses),
                    reason: None,
                }))
            }
            9 => Value::from(self.object(depth)?),
            10 => {
                let mut list = List::new();
                for _ in 0..self.count()? {
                    let slot = self.slot(depth)?;
                    list.push(slot)?;
                }
                Value::from(list)
            }
            11 => {
                let (rows, columns) = (self.count()?, self.count()?);
                let mut array = Array::new(rows, columns)?;
                for _ in 0..self.count()? {
                    let (row, column) = (self.count()?, self.count()?);
                    let slot = self.slot(depth)?;
                    array.set(row, column, slot)?;
                }
                for (line, id) in self.lines()? {
                    array.set_row_style(line as usize, Some(StyleId(id)))?;
                }
                for (line, id) in self.lines()? {
                    array.set_column_style(line as usize, Some(StyleId(id)))?;
                }
                Value::from(array)
            }
            12 => {
                let mut fields = Vec::new();
                for _ in 0..self.count()? {
                    let id = FieldId(self.u32()?);
                    fields.push(Field { id, name: self.text()? });
                }
                let next = self.u32()?;
                let mut rows = Vec::new();
                for _ in 0..self.count()? {
                    let mut cells = Vec::with_capacity(fields.len());
                    for _ in 0..fields.len() {
                        cells.push(self.slot(depth)?);
                    }
                    let style = self.option_u32()?.map(StyleId);
                    rows.push((cells, style, self.option_u32()?));
                }
                let styles: BTreeMap<FieldId, StyleId> = self
                    .lines()?
                    .into_iter()
                    .map(|(f, id)| (FieldId(f), StyleId(id)))
                    .collect();
                let widths: BTreeMap<FieldId, u32> = self
                    .lines()?
                    .into_iter()
                    .map(|(f, units)| (FieldId(f), units))
                    .collect();
                let mut table = Table::from_parts(fields, next, rows, styles, widths)?;
                for (field, id) in self.lines()? {
                    table.set_field_validation(FieldId(field), Some(ValidationId(id)))?;
                }
                let mut filters = Vec::new();
                for _ in 0..self.count()? {
                    let field = FieldId(self.u32()?);
                    let op = FilterOp::of_byte(self.u8()?).ok_or(EngineError::RecordMismatch)?;
                    filters.push(RowFilter {
                        field,
                        op,
                        value: self.value(depth)?,
                    });
                }
                table.set_filters(filters)?;
                Value::from(table)
            }
            13 => {
                let mut grid = Grid::new();
                for _ in 0..self.count()? {
                    let (row, column) = (self.u32()?, self.u32()?);
                    let slot = self.slot(depth)?;
                    grid.set(row, column, slot)?;
                }
                for (line, id) in self.lines()? {
                    grid.set_row_style(line, Some(StyleId(id)))?;
                }
                for (line, id) in self.lines()? {
                    grid.set_column_style(line, Some(StyleId(id)))?;
                }
                for (line, units) in self.lines()? {
                    grid.set_row_size(line, Some(units))?;
                }
                for (line, units) in self.lines()? {
                    grid.set_column_size(line, Some(units))?;
                }
                for axis in [Axis::Rows, Axis::Columns] {
                    for (line, id) in self.lines()? {
                        grid.set_line_validation(axis, line, Some(ValidationId(id)))?;
                    }
                }
                Value::from(grid)
            }
            _ => return Err(wrong),
        })
    }

    pub(super) fn error_kind(&mut self) -> Opened<ErrorKind> {
        crate::wire::codes::error_of(self.u8()?).ok_or(EngineError::RecordMismatch)
    }
}
