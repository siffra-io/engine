//! R195: reading slots. A formula is read as its text (`Input::Text`) and
//! compiled once every name in the file is claimed. A kind this reader
//! doesn't know, written from tag 64 with its length, is stepped over and
//! opened as `#VALUE!` with the reason `newer_kind` (F5).

use std::collections::BTreeMap;

use crate::address::{Address, Keys};
use crate::error::EngineError;
use crate::file::bytes::{FileReader, damaged};
use crate::file::refs::{Read, read_address, read_position};
use crate::file::values_out::*;
use crate::filters::{FilterOp, RowFilter};
use crate::grid::Grid;
use crate::kinds::{ErrorKind, ValueKind};
use crate::lines::Axis;
use crate::list::List;
use crate::object::Object;
use crate::shared::Shared;
use crate::slot::{Input, Slot, StyleId, ValidationId};
use crate::table::{Field, FieldId, Table};
use crate::value::{ErrorValue, Literal, Reason, Value};

/// The reason a value of a kind this reader doesn't know opens with (R195).
pub(crate) const NEWER_KIND: &str = "newer_kind";

/// Deeper than any value R134 lets the engine hold, with room: a file
/// nested past it is damage, never a stack overflow.
const DEEPEST: usize = 40;

pub(crate) struct Reader<'t, 'k> {
    pub(crate) texts: &'t Read,
    pub(crate) keys: &'k mut Keys,
    /// Set when a value of a kind this reader doesn't know was stepped over
    /// (R197: the chunk is at risk).
    pub(crate) newer: bool,
}

fn style(id: u64) -> Result<Option<StyleId>, EngineError> {
    (id != 0)
        .then(|| u32::try_from(id).map(StyleId))
        .transpose()
        .map_err(|_| EngineError::DamagedFile)
}

fn validation(id: u64) -> Result<Option<ValidationId>, EngineError> {
    (id != 0)
        .then(|| u32::try_from(id).map(ValidationId))
        .transpose()
        .map_err(|_| EngineError::DamagedFile)
}

/// A number written plus one, 0 for none (R195).
fn plus_one(r: &mut FileReader<'_>) -> Result<Option<u32>, EngineError> {
    Ok(match r.u32()? {
        0 => None,
        n => Some(n - 1),
    })
}

fn checked<T>(result: Result<T, EngineError>) -> Result<T, EngineError> {
    result.map_err(|_| EngineError::DamagedFile)
}

impl Reader<'_, '_> {
    pub(crate) fn slot(&mut self, r: &mut FileReader<'_>) -> Result<Slot, EngineError> {
        self.slot_at(r, 0)
    }

    fn slot_at(&mut self, r: &mut FileReader<'_>, depth: usize) -> Result<Slot, EngineError> {
        if depth > DEEPEST {
            return damaged();
        }
        let tag = r.u8()?;
        if tag == T_RECORD {
            let style = style(r.var()?)?;
            let validation = validation(r.var()?)?;
            let mut slot = self.slot_at(r, depth + 1)?;
            if slot.style.is_some() || slot.validation.is_some() {
                return damaged();
            }
            slot.style = style;
            slot.validation = validation;
            return Ok(slot);
        }
        if tag == T_FORMULA {
            let text = self.texts.text(r)?.to_string();
            return Ok(Slot {
                input: Input::Text(text),
                style: None,
                validation: None,
            });
        }
        Ok(Slot::new(self.tagged(r, tag, depth)?))
    }

    pub(crate) fn value(&mut self, r: &mut FileReader<'_>) -> Result<Value, EngineError> {
        let tag = r.u8()?;
        self.tagged(r, tag, 0)
    }

    pub(crate) fn literal(&mut self, r: &mut FileReader<'_>, tag: u8) -> Result<Option<Literal>, EngineError> {
        let number = |r: &mut FileReader<'_>| -> Result<f64, EngineError> {
            let n = r.f64()?;
            if n.is_finite() {
                Ok(if n == 0.0 { 0.0 } else { n })
            } else {
                damaged()
            }
        };
        Ok(Some(match tag {
            T_NUMBER => Literal::Number(number(r)?),
            T_TRUE => Literal::Boolean(true),
            T_FALSE => Literal::Boolean(false),
            T_TEXT => Literal::Text(self.texts.text(r)?.into()),
            T_DATE => Literal::Date(number(r)?),
            T_TIME => Literal::Time(number(r)?),
            T_DATETIME => Literal::DateTime(number(r)?),
            T_DURATION => Literal::Duration(number(r)?),
            _ => return Ok(None),
        }))
    }

    fn tagged(&mut self, r: &mut FileReader<'_>, tag: u8, depth: usize) -> Result<Value, EngineError> {
        if depth > DEEPEST {
            return damaged();
        }
        if let Some(literal) = self.literal(r, tag)? {
            return Ok(Value::Literal(literal));
        }
        Ok(match tag {
            T_EMPTY => Value::Empty,
            T_ERROR => self.error(r)?,
            T_OBJECT => Value::Object(Shared::new(self.object_at(r, depth)?)),
            T_LIST => {
                let n = r.count()?;
                let mut slots = Vec::with_capacity(n);
                for _ in 0..n {
                    slots.push(self.slot_at(r, depth + 1)?);
                }
                checked(List::from_slots(slots))?.into()
            }
            T_ARRAY => self.array(r, depth)?,
            T_TABLE => self.table(r, depth)?.into(),
            T_CALCULATED_TABLE => {
                let mut inner = FileReader::new(r.blob()?);
                let table = self.table(&mut inner, depth)?;
                let n = inner.count()?;
                let mut formulas = Vec::with_capacity(n);
                for _ in 0..n {
                    let field = FieldId(inner.u32()?);
                    formulas.push((field, Input::Text(self.texts.text(&mut inner)?.to_string())));
                }
                inner.end()?;
                // With none it would be a plain Table (R239).
                if formulas.is_empty() {
                    return damaged();
                }
                checked(table.with_field_formulas(formulas))?.into()
            }
            T_GRID => grid_lines(r)?.into(),
            tag if tag >= T_SIZED => {
                r.blob()?;
                self.newer_kind()
            }
            _ => return damaged(),
        })
    }

    /// R195: a kind from a newer version, stepped over.
    fn newer_kind(&mut self) -> Value {
        self.newer = true;
        Value::Error(Shared::new(ErrorValue {
            reason: Some(Shared::new(Reason::new(NEWER_KIND))),
            ..ErrorValue::new(ErrorKind::Value)
        }))
    }

    pub(crate) fn object(&mut self, r: &mut FileReader<'_>) -> Result<Object, EngineError> {
        self.object_at(r, 0)
    }

    fn object_at(&mut self, r: &mut FileReader<'_>, depth: usize) -> Result<Object, EngineError> {
        let n = r.count()?;
        let mut object = Object::new();
        for _ in 0..n {
            let key = self.texts.text(r)?.to_string();
            let slot = self.slot_at(r, depth + 1)?;
            if checked(object.set(&key, slot))?.is_some() {
                return damaged();
            }
        }
        Ok(object)
    }

    fn address(&mut self, r: &mut FileReader<'_>) -> Result<Address, EngineError> {
        read_address(r, self.texts, self.keys)
    }

    fn error(&mut self, r: &mut FileReader<'_>) -> Result<Value, EngineError> {
        let name = self.texts.text(r)?;
        let known = ErrorKind::ALL.iter().copied().find(|kind| kind.model_name() == name);
        let mut error = ErrorValue::new(known.unwrap_or(ErrorKind::Value));
        match r.u8()? {
            0 => {}
            1 => {
                error.origin = match r.u8()? {
                    0 => None,
                    1 => Some(self.address(r)?),
                    _ => return damaged(),
                };
                let n = r.count()?;
                let mut addresses = Vec::with_capacity(n);
                for _ in 0..n {
                    addresses.push(self.address(r)?);
                }
                error.addresses = Shared::from(addresses);
                error.reason = match r.u8()? {
                    0 => None,
                    1 => Some(Shared::new(self.reason(r)?)),
                    _ => return damaged(),
                };
            }
            _ => return damaged(),
        }
        // An error kind from a newer version opens as `#VALUE!`, saying so.
        if known.is_none() {
            return Ok(self.newer_kind());
        }
        Ok(Value::Error(Shared::new(error)))
    }

    fn reason(&mut self, r: &mut FileReader<'_>) -> Result<Reason, EngineError> {
        let mut reason = Reason::new(self.texts.text(r)?);
        reason.function = match r.u8()? {
            0 => None,
            1 => Some(self.texts.text(r)?.into()),
            _ => return damaged(),
        };
        reason.argument = r.u32()?;
        let n = r.count()?;
        for _ in 0..n {
            let tag = r.u8()?;
            reason
                .values
                .push(self.literal(r, tag)?.ok_or(EngineError::DamagedFile)?);
        }
        reason.received = match r.u8()? {
            0 => None,
            n => Some(*ValueKind::ALL.get(usize::from(n) - 1).ok_or(EngineError::DamagedFile)?),
        };
        Ok(reason)
    }

    fn array(&mut self, r: &mut FileReader<'_>, depth: usize) -> Result<Value, EngineError> {
        let rows = r.count()?;
        let columns = r.var()? as usize;
        let mut array = checked(crate::array::Array::new(rows, columns))?;
        let filled = r.count()?;
        for _ in 0..filled {
            let row = read_position(r)? as usize;
            let column = read_position(r)? as usize;
            let slot = self.slot_at(r, depth + 1)?;
            checked(array.set(row, column, slot))?;
        }
        for axis in [Axis::Rows, Axis::Columns] {
            let n = r.count()?;
            for _ in 0..n {
                let line = read_position(r)? as usize;
                let id = style(r.var()?)?.ok_or(EngineError::DamagedFile)?;
                checked(match axis {
                    Axis::Rows => array.set_row_style(line, Some(id)),
                    Axis::Columns => array.set_column_style(line, Some(id)),
                })?;
            }
        }
        Ok(array.into())
    }

    fn table(&mut self, r: &mut FileReader<'_>, depth: usize) -> Result<Table, EngineError> {
        let next_field = r.u32()?;
        let n = r.count()?;
        let mut fields = Vec::with_capacity(n);
        let mut field_styles = BTreeMap::new();
        let mut field_widths = BTreeMap::new();
        let mut field_validations = Vec::new();
        for _ in 0..n {
            let id = FieldId(r.u32()?);
            let name = self.texts.text(r)?.into();
            if let Some(style) = plus_one(r)? {
                field_styles.insert(id, StyleId(style));
            }
            if let Some(width) = checked(crate::limits::line_size(plus_one(r)?))? {
                field_widths.insert(id, width);
            }
            if let Some(rule) = plus_one(r)? {
                field_validations.push((id, ValidationId(rule)));
            }
            fields.push(Field { id, name });
        }
        let count = r.count()?;
        let mut rows = Vec::with_capacity(count);
        for _ in 0..count {
            let style = plus_one(r)?.map(StyleId);
            let height = checked(crate::limits::line_size(plus_one(r)?))?;
            let mut cells = Vec::with_capacity(fields.len());
            for _ in 0..fields.len() {
                cells.push(self.slot_at(r, depth + 1)?);
            }
            rows.push((cells, style, height));
        }
        let mut table = checked(Table::from_parts(fields, next_field, rows, field_styles, field_widths))?;
        for (field, rule) in field_validations {
            checked(table.set_field_validation(field, Some(rule)))?;
        }
        let n = r.count()?;
        let mut filters = Vec::with_capacity(n);
        for _ in 0..n {
            let field = FieldId(r.u32()?);
            let op = FilterOp::of_byte(r.u8()?).ok_or(EngineError::DamagedFile)?;
            let value = self.tagged_value(r, depth)?;
            filters.push(RowFilter { field, op, value });
        }
        checked(table.set_filters(filters))?;
        Ok(table)
    }

    fn tagged_value(&mut self, r: &mut FileReader<'_>, depth: usize) -> Result<Value, EngineError> {
        let tag = r.u8()?;
        self.tagged(r, tag, depth + 1)
    }
}

/// A Grid's line lists (R195), with no cells yet.
fn grid_lines(r: &mut FileReader<'_>) -> Result<Grid, EngineError> {
    let mut grid = Grid::new();
    for list in 0..6 {
        let n = r.count()?;
        for _ in 0..n {
            let line = read_position(r)?;
            let value = r.u32()?;
            let some = |v: u32| (v != 0).then_some(v).ok_or(EngineError::DamagedFile);
            checked(match list {
                0 => grid.set_row_style(line, Some(StyleId(some(value)?))).map(drop),
                1 => grid.set_column_style(line, Some(StyleId(some(value)?))).map(drop),
                2 => grid.set_row_size(line, Some(value)).map(drop),
                3 => grid.set_column_size(line, Some(value)).map(drop),
                4 => grid
                    .set_line_validation(Axis::Rows, line, Some(ValidationId(some(value)?)))
                    .map(drop),
                _ => grid
                    .set_line_validation(Axis::Columns, line, Some(ValidationId(some(value)?)))
                    .map(drop),
            })?;
        }
    }
    Ok(grid)
}
