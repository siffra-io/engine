//! R108: "new #k" inside the values an operation carries: the style and
//! validation ids of every slot, and the row and column styles of a Grid,
//! Table or Array. A value with none in it is left as it is, shared.

use crate::error::EngineError;
use crate::lines::Axis;
use crate::new_ids::{Before, NewId, id, option};
use crate::object::Object;
use crate::shared::Shared;
use crate::slot::{Input, Slot};
use crate::value::Value;

/// A slot's own style and validation ids, and those of every slot in its
/// value.
pub(crate) fn in_slot(slot: &mut Slot, made: Before) -> Result<(), EngineError> {
    option(&mut slot.style, made)?;
    option(&mut slot.validation, made)?;
    match &mut slot.input {
        Input::Value(value) => in_value(value, made),
        Input::Formula(_) | Input::Text(_) => Ok(()),
    }
}

pub(crate) fn in_object(object: &mut Object, made: Before) -> Result<(), EngineError> {
    if !object.entries().any(|(_, slot)| mentions(slot)) {
        return Ok(());
    }
    let keys: Vec<String> = object.entries().map(|(key, _)| key.to_string()).collect();
    for key in keys {
        object.update(&key, |slot| in_slot(slot, made)).unwrap_or(Ok(()))?;
    }
    Ok(())
}

/// Every slot in a value, and the row and column styles of a Grid, Table or
/// Array. A value with no "new #k" in it is left as it is, shared.
pub(crate) fn in_value(value: &mut Value, made: Before) -> Result<(), EngineError> {
    if !value_mentions(value) {
        return Ok(());
    }
    match value {
        Value::Empty | Value::Literal(_) | Value::Error(_) | Value::Function(_) => Ok(()),
        Value::Object(object) => in_object(Shared::make_mut(object), made),
        Value::List(list) => {
            let list = Shared::make_mut(list);
            for index in 0..list.len() {
                let Some(mut slot) = list.get(index).cloned() else {
                    continue;
                };
                in_slot(&mut slot, made)?;
                list.set(index, slot)?;
            }
            Ok(())
        }
        Value::Array(array) => {
            let array = Shared::make_mut(array);
            let cells: Vec<_> = array.filled_cells().map(|(at, slot)| (at, slot.clone())).collect();
            for ((row, column), mut slot) in cells {
                in_slot(&mut slot, made)?;
                array.set(row, column, slot)?;
            }
            let rows: Vec<_> = array.row_styles().collect();
            for (row, mut style) in rows {
                id(&mut style, made)?;
                array.set_row_style(row, Some(style))?;
            }
            let columns: Vec<_> = array.column_styles().collect();
            for (column, mut style) in columns {
                id(&mut style, made)?;
                array.set_column_style(column, Some(style))?;
            }
            Ok(())
        }
        Value::Table(table) => {
            let table = Shared::make_mut(table);
            let fields: Vec<_> = table.fields().iter().map(|field| field.id).collect();
            for row in 0..table.row_count() {
                for &field in &fields {
                    let Some(mut slot) = table.get(row, field).cloned() else {
                        continue;
                    };
                    in_slot(&mut slot, made)?;
                    table.set(row, field, slot)?;
                }
                if let Some(mut style) = table.row_style(row) {
                    id(&mut style, made)?;
                    table.set_row_style(row, Some(style))?;
                }
            }
            for field in fields {
                if let Some(mut style) = table.field_style(field) {
                    id(&mut style, made)?;
                    table.set_field_style(field, Some(style))?;
                }
                if let Some(mut validation) = table.field_validation(field) {
                    id(&mut validation, made)?;
                    table.set_field_validation(field, Some(validation))?;
                }
            }
            Ok(())
        }
        Value::Grid(grid) => {
            let grid = Shared::make_mut(grid);
            let cells: Vec<_> = grid.cells_current().map(|(at, slot)| (at, slot.into_owned())).collect();
            for ((row, column), mut slot) in cells {
                if mentions(&slot) {
                    in_slot(&mut slot, made)?;
                    grid.set(row, column, slot)?;
                }
            }
            let rows: Vec<_> = grid.row_styles().collect();
            for (row, mut style) in rows {
                id(&mut style, made)?;
                grid.set_row_style(row, Some(style))?;
            }
            let columns: Vec<_> = grid.column_styles().collect();
            for (column, mut style) in columns {
                id(&mut style, made)?;
                grid.set_column_style(column, Some(style))?;
            }
            for axis in [Axis::Rows, Axis::Columns] {
                let lines: Vec<_> = match axis {
                    Axis::Rows => grid.row_validations().collect(),
                    Axis::Columns => grid.column_validations().collect(),
                };
                for (line, mut validation) in lines {
                    id(&mut validation, made)?;
                    grid.set_line_validation(axis, line, Some(validation))?;
                }
            }
            Ok(())
        }
    }
}

fn new_option<T: NewId>(value: Option<T>) -> bool {
    value.is_some_and(|value| value.index().is_some())
}

fn mentions(slot: &Slot) -> bool {
    new_option(slot.style)
        || new_option(slot.validation)
        || match &slot.input {
            Input::Value(value) => value_mentions(value),
            Input::Formula(_) | Input::Text(_) => false,
        }
}

fn value_mentions(value: &Value) -> bool {
    match value {
        Value::Empty | Value::Literal(_) | Value::Error(_) | Value::Function(_) => false,
        Value::Object(object) => object.entries().any(|(_, slot)| mentions(slot)),
        Value::List(list) => list.iter().any(mentions),
        Value::Array(array) => {
            array.filled_cells().any(|(_, slot)| mentions(slot))
                || array
                    .row_styles()
                    .chain(array.column_styles())
                    .any(|(_, style)| style.index().is_some())
        }
        Value::Table(table) => {
            (0..table.row_count()).any(|row| {
                new_option(table.row_style(row))
                    || table
                        .fields()
                        .iter()
                        .any(|field| table.get(row, field.id).is_some_and(mentions))
            }) || table
                .fields()
                .iter()
                .any(|field| new_option(table.field_style(field.id)))
                || table.field_validations().any(|(_, id)| id.index().is_some())
        }
        Value::Grid(grid) => {
            grid.cells().any(|(_, slot)| mentions(slot))
                || grid
                    .row_styles()
                    .chain(grid.column_styles())
                    .any(|(_, style)| style.index().is_some())
                || grid
                    .row_validations()
                    .chain(grid.column_validations())
                    .any(|(_, id)| id.index().is_some())
        }
    }
}
