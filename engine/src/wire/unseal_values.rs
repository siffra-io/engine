//! R102, R104: reading a sealed record's slots, Objects and values back.

use crate::array::Array;
use crate::error::EngineError;
use crate::field_formulas::FieldFormulaEntry;
use crate::filters::{FilterOp, RowFilter};
use crate::grid::Grid;
use crate::kinds::ErrorKind;
use crate::lines::Axis;
use crate::list::List;
use crate::object::Object;
use crate::shared::Shared;
use crate::slot::{Input, Slot, StyleId, ValidationId};
use crate::table::{Field, FieldId, Table, TableRow};
use crate::table_rows::{RowsChange, RowsEntry};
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
        Ok(Slot {
            input: self.input(depth)?,
            style: self.option_u32()?.map(StyleId),
            validation: self.option_u32()?.map(ValidationId),
        })
    }

    fn input(&mut self, depth: usize) -> Opened<Input> {
        let depth = Self::deeper(depth)?;
        Ok(match self.u8()? {
            0 => Input::Value(self.value(depth)?),
            1 => {
                let node = self.node(depth)?;
                Input::Formula(self.doc.intern(node))
            }
            _ => return Err(EngineError::RecordMismatch),
        })
    }

    /// A calculated field's formula: never a value (R239).
    fn formula(&mut self, depth: usize) -> Opened<Input> {
        match self.input(depth)? {
            formula @ Input::Formula(_) => Ok(formula),
            _ => Err(EngineError::RecordMismatch),
        }
    }

    /// A calculated field's formula before and after, and what its cells
    /// held (R239).
    pub(super) fn field_formula_entry(&mut self) -> Opened<FieldFormulaEntry> {
        let at = self.address()?;
        let field = FieldId(self.u32()?);
        let count = self.place()?;
        let before = if self.present()? { Some(self.formula(0)?) } else { None };
        let after = if self.present()? { Some(self.formula(0)?) } else { None };
        let mut held = Vec::new();
        for _ in 0..self.count()? {
            held.push((self.u32()?, self.input(0)?));
        }
        Ok(FieldFormulaEntry {
            at,
            field,
            count,
            before,
            after,
            held,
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
            tag @ (12 | 14) => {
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
                table.set_filters(self.filters(depth)?)?;
                if tag == 14 {
                    let mut formulas = Vec::new();
                    for _ in 0..self.count()? {
                        formulas.push((FieldId(self.u32()?), self.formula(depth)?));
                    }
                    table = table.with_field_formulas(formulas)?;
                }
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

    fn filters(&mut self, depth: usize) -> Opened<Vec<RowFilter>> {
        let mut filters = Vec::new();
        for _ in 0..self.count()? {
            let field = FieldId(self.u32()?);
            let op = FilterOp::of_byte(self.u8()?).ok_or(EngineError::RecordMismatch)?;
            let value = self.value(depth)?;
            filters.push(RowFilter { field, op, value });
        }
        Ok(filters)
    }

    /// A change to a Table's rows (R240).
    pub(super) fn rows_entry(&mut self) -> Opened<RowsEntry> {
        let at = self.address()?;
        let mut fields = Vec::new();
        for _ in 0..self.count()? {
            fields.push(FieldId(self.u32()?));
        }
        let count = self.place()?;
        let change = match self.u8()? {
            0 => RowsChange::Inserted {
                at: self.place()?,
                rows: self.rows(fields.len())?,
            },
            1 => RowsChange::Deleted {
                at: self.place()?,
                rows: self.rows(fields.len())?,
            },
            2 => {
                let (before, after) = (self.u64()?, self.u64()?);
                let mut order = Vec::new();
                for _ in 0..self.count()? {
                    order.push(self.u32()?);
                }
                RowsChange::Ordered { order, before, after }
            }
            3 => RowsChange::Filtered {
                before: self.filters(0)?,
                after: self.filters(0)?,
            },
            _ => return Err(EngineError::RecordMismatch),
        };
        Ok(RowsEntry {
            at,
            fields,
            count,
            change,
        })
    }

    fn rows(&mut self, fields: usize) -> Opened<Vec<TableRow>> {
        let mut rows = Vec::new();
        for _ in 0..self.count()? {
            let mut row = TableRow::new(Vec::with_capacity(fields));
            for _ in 0..fields {
                row.cells.push(self.slot(0)?);
            }
            row.style = self.option_u32()?.map(StyleId);
            row.height = self.option_u32()?;
            rows.push(row);
        }
        Ok(rows)
    }

    pub(super) fn error_kind(&mut self) -> Opened<ErrorKind> {
        crate::wire::codes::error_of(self.u8()?).ok_or(EngineError::RecordMismatch)
    }
}
