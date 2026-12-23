//! R112: a transaction's operations written as bytes (the step 8 command
//! list, SPEC.md "Commands"), and the helpers both directions share.
//!
//! Positions count from 1, as everywhere on the wire (R111). Style and
//! validation ids are written as 4 bytes, 0 for none: real ids start at 1.

use crate::address::{Address, Keys, Root, Step};
use crate::document::DATA;
use crate::error::EngineError;
use crate::fill::FillTo;
use crate::fill_series::FillMode;
use crate::filters::{FilterOp, RowFilter};
use crate::grid::Grid;
use crate::lines::Axis;
use crate::names::Named;
use crate::slot::{Slot, StyleId, ValidationId};
use crate::table::FieldId;
use crate::transaction::{Operation, Transaction};
use crate::value::Value;
use crate::wire::bytes::{ByteReader, ByteWriter, malformed};
use crate::wire::codes::{kind, operation_byte};
use crate::wire::references::{KeyTable, read_reference, write_address, write_reference};
use crate::wire::values::{read_value, write_object, write_optional_text, write_value};

pub(super) fn one(position: u32) -> u32 {
    position.saturating_add(1)
}

pub(super) fn from_one(position: u32) -> Result<u32, EngineError> {
    position.checked_sub(1).ok_or_else(malformed)
}

fn wide(position: usize) -> Result<u32, EngineError> {
    u32::try_from(position).map_err(|_| EngineError::OutOfRange)
}

fn write_id(w: &mut ByteWriter, id: Option<u32>) -> Result<(), EngineError> {
    match id {
        None => w.u32(0),
        // Ids start at 1, so 0 can only mean none.
        Some(0) => return Err(EngineError::OutOfRange),
        Some(id) => w.u32(id),
    }
    Ok(())
}

pub(super) fn read_id(r: &mut ByteReader<'_>) -> Result<Option<u32>, EngineError> {
    Ok(match r.u32()? {
        0 => None,
        id => Some(id),
    })
}

fn write_axis(w: &mut ByteWriter, axis: Axis) {
    w.u8(match axis {
        Axis::Rows => 0,
        Axis::Columns => 1,
    });
}

pub(super) fn read_axis(r: &mut ByteReader<'_>) -> Result<Axis, EngineError> {
    match r.u8()? {
        0 => Ok(Axis::Rows),
        1 => Ok(Axis::Columns),
        _ => Err(malformed()),
    }
}

/// A slot sent in an operation: its value, style id and validation id
/// (R31). A formula goes as its text, kind 14. An empty Grid is the
/// one Grid there is a byte for (R111).
fn write_slot(w: &mut ByteWriter, slot: &Slot, keys: &Keys) -> Result<(), EngineError> {
    match slot.value() {
        Some(Value::Grid(grid)) if grid.is_empty() => w.u8(kind::EMPTY_GRID),
        _ => crate::wire::values::write_slot_value(w, slot, keys)?,
    }
    write_id(w, slot.style.map(|id| id.0))?;
    write_id(w, slot.validation.map(|id| id.0))
}

/// Reads a slot. `data_of_block` says whether the slot is a block's `data`,
/// the one place an empty Grid is read (R111).
pub(super) fn read_slot(
    r: &mut ByteReader<'_>,
    keys: &mut KeyTable<'_>,
    data_of_block: bool,
) -> Result<Slot, EngineError> {
    let mut slot = if r.peek()? == kind::EMPTY_GRID {
        r.u8()?;
        if !data_of_block {
            return Err(EngineError::InvalidShape);
        }
        Slot::new(Value::from(Grid::new()))
    } else {
        crate::wire::values::read_slot_nested(r, keys, 0)?
    };
    slot.style = read_id(r)?.map(StyleId);
    slot.validation = read_id(r)?.map(ValidationId);
    Ok(slot)
}

/// True for a block's own `data` key (R111).
pub(super) fn is_block_data(at: &Address, keys: &KeyTable<'_>) -> bool {
    matches!(at.root, Root::Block(_)) && matches!(at.path.as_slice(), [Step::Key(id)] if keys.key(*id) == Some(DATA))
}

fn write_named(w: &mut ByteWriter, content: &Named, keys: &Keys) -> Result<(), EngineError> {
    match content {
        Named::Value(slot) => {
            w.u8(0);
            write_slot(w, slot, keys)
        }
        Named::Reference(reference) => {
            w.u8(1);
            write_reference(w, reference, keys)
        }
    }
}

pub(super) fn read_named(r: &mut ByteReader<'_>, keys: &mut KeyTable<'_>) -> Result<Named, EngineError> {
    match r.u8()? {
        0 => Ok(Named::Value(read_slot(r, keys, false)?)),
        1 => Ok(Named::Reference(read_reference(r, keys)?)),
        _ => Err(malformed()),
    }
}

pub(super) fn write_some_address(w: &mut ByteWriter, at: &Address, keys: &Keys) {
    write_address(w, Some(at), keys);
}

/// Writes a transaction (R112): the count of operations, then each one's
/// byte and fields.
pub(crate) fn write_transaction(w: &mut ByteWriter, transaction: &Transaction, keys: &Keys) -> Result<(), EngineError> {
    w.count(transaction.operations.len());
    for operation in &transaction.operations {
        write_operation(w, operation, keys)?;
    }
    Ok(())
}

fn write_operation(w: &mut ByteWriter, operation: &Operation, keys: &Keys) -> Result<(), EngineError> {
    w.u8(operation_byte(operation.kind()));
    match operation {
        Operation::SetValue { at, value } => {
            write_some_address(w, at, keys);
            write_value(w, value, keys)?;
        }
        Operation::SetFormula { at, text } => {
            write_some_address(w, at, keys);
            w.text(text);
        }
        Operation::SetProperty { at, slot } => {
            write_some_address(w, at, keys);
            write_slot(w, slot, keys)?;
        }
        Operation::RemoveProperty { at } => write_some_address(w, at, keys),
        Operation::SetStyle { at, style } => {
            write_some_address(w, at, keys);
            write_id(w, style.map(|id| id.0))?;
        }
        Operation::SetValidation { at, validation } => {
            write_some_address(w, at, keys);
            write_id(w, validation.map(|id| id.0))?;
        }
        Operation::AddBlock => {}
        Operation::RenameBlock { block, name } => {
            w.u64(block.0);
            w.text(name);
        }
        Operation::MoveBlock { block, layout } => {
            w.u64(block.0);
            write_value(w, layout, keys)?;
        }
        Operation::RemoveBlock { block } => w.u64(block.0),
        Operation::CopyBlock { block, name, layout } => {
            w.u64(block.0);
            w.text(name);
            write_value(w, layout, keys)?;
        }
        Operation::CopyBlocks { copies } => {
            w.count(copies.len());
            for copy in copies {
                w.u64(copy.block.0);
                w.text(&copy.name);
                write_value(w, &copy.layout, keys)?;
            }
        }
        Operation::AddName { name, content } => {
            w.text(name);
            write_named(w, content, keys)?;
        }
        Operation::ChangeName { name, content } => {
            w.u32(name.0);
            write_named(w, content, keys)?;
        }
        Operation::RenameName { name, to } => {
            w.u32(name.0);
            w.text(to);
        }
        Operation::RemoveName { name } => w.u32(name.0),
        Operation::AddSheet { name } => w.text(name),
        Operation::RenameSheet { sheet, name } => {
            w.u32(sheet.0);
            w.text(name);
        }
        Operation::RemoveSheet { sheet } => w.u32(sheet.0),
        Operation::SetSheetHidden { sheet, hidden } => {
            w.u32(sheet.0);
            w.u8(u8::from(*hidden));
        }
        Operation::SetSheetLocked { sheet, locked } => {
            w.u32(sheet.0);
            w.u8(u8::from(*locked));
        }
        Operation::SetSheetColor { sheet, color } => {
            w.u32(sheet.0);
            write_optional_text(w, color.as_deref());
        }
        Operation::MoveSheet { sheet, to } => {
            w.u32(sheet.0);
            w.u32(*to as u32 + 1);
        }
        Operation::AddComment { anchor, message } => {
            write_some_address(w, anchor, keys);
            write_object(w, message, keys)?;
        }
        Operation::AddMessage { comment, message } => {
            w.u32(comment.0);
            write_object(w, message, keys)?;
        }
        Operation::RemoveComment { comment } => w.u32(comment.0),
        Operation::SetComment { comment, object } => {
            w.u32(comment.0);
            write_object(w, object, keys)?;
        }
        Operation::SetSettings { object } => write_object(w, object, keys)?,
        Operation::InsertLines { block, axis, at, count } | Operation::DeleteLines { block, axis, at, count } => {
            w.u64(block.0);
            write_axis(w, *axis);
            w.u32(one(*at));
            w.u32(*count);
        }
        Operation::InsertRows { table, at, rows } => {
            write_some_address(w, table, keys);
            w.u32(one(wide(*at)?));
            w.count(rows.len());
            for row in rows {
                w.count(row.len());
                for slot in row {
                    write_slot(w, slot, keys)?;
                }
            }
        }
        Operation::DeleteRows { table, at, count } => {
            write_some_address(w, table, keys);
            w.u32(one(wide(*at)?));
            w.u32(wide(*count)?);
        }
        Operation::SortRows {
            table,
            field,
            descending,
        } => {
            write_some_address(w, table, keys);
            w.u32(field.0);
            w.u8(u8::from(*descending));
        }
        Operation::ReorderRows { table, order } => {
            write_some_address(w, table, keys);
            w.count(order.len());
            for &position in order {
                w.u32(one(wide(position)?));
            }
        }
        Operation::InsertField { table, at, name } => {
            write_some_address(w, table, keys);
            w.u32(one(wide(*at)?));
            w.text(name);
        }
        Operation::DeleteFields { table, fields } => {
            write_some_address(w, table, keys);
            w.count(fields.len());
            for field in fields {
                w.u32(field.0);
            }
        }
        Operation::RenameProperty { at, name } => {
            write_some_address(w, at, keys);
            w.text(name);
        }
        Operation::RenameField { table, field, name } => {
            write_some_address(w, table, keys);
            w.u32(field.0);
            w.text(name);
        }
        Operation::MoveField { table, field, to } => {
            write_some_address(w, table, keys);
            w.u32(field.0);
            w.u32(one(wide(*to)?));
        }
        Operation::InsertItems { list, at, items } => {
            write_some_address(w, list, keys);
            w.u32(one(wide(*at)?));
            w.count(items.len());
            for slot in items {
                write_slot(w, slot, keys)?;
            }
        }
        Operation::DeleteItems { list, at, count } => {
            write_some_address(w, list, keys);
            w.u32(one(wide(*at)?));
            w.u32(wide(*count)?);
        }
        Operation::CopyCells {
            from,
            rows,
            columns,
            to,
            at,
        }
        | Operation::MoveCells {
            from,
            rows,
            columns,
            to,
            at,
        } => {
            w.u64(from.0);
            for line in [rows.0, rows.1, columns.0, columns.1] {
                w.u32(one(line));
            }
            w.u64(to.0);
            w.u32(one(at.0));
            w.u32(one(at.1));
        }
        Operation::Fill {
            block,
            rows,
            columns,
            to,
            count,
            mode,
        } => {
            w.u64(block.0);
            for line in [rows.0, rows.1, columns.0, columns.1] {
                w.u32(one(line));
            }
            w.u8(match to {
                FillTo::Down => 0,
                FillTo::Up => 1,
                FillTo::Right => 2,
                FillTo::Left => 3,
            });
            w.u32(*count);
            w.u8(match mode {
                FillMode::Copy => 0,
                FillMode::Series => 1,
                FillMode::SeriesFromOne => 2,
            });
        }
        Operation::SetLineStyle { at, axis, line, style } => {
            write_some_address(w, at, keys);
            write_axis(w, *axis);
            w.u32(one(*line));
            write_id(w, style.map(|id| id.0))?;
        }
        Operation::SetFilters { table, filters } => {
            write_some_address(w, table, keys);
            write_filters(w, filters, keys)?;
        }
        Operation::SetFieldFormula { table, field, text } => {
            write_some_address(w, table, keys);
            w.u32(field.0);
            write_optional_text(w, text.as_deref());
        }
        Operation::SetLineValidation {
            at,
            axis,
            line,
            validation,
        } => {
            write_some_address(w, at, keys);
            write_axis(w, *axis);
            w.u32(one(*line));
            write_id(w, validation.map(|id| id.0))?;
        }
        Operation::SetLineSize { at, axis, line, size } => {
            write_some_address(w, at, keys);
            write_axis(w, *axis);
            w.u32(one(*line));
            // A size of 0 is a size, so it has its own presence byte.
            w.u8(u8::from(size.is_some()));
            w.u32(size.unwrap_or(0));
        }
        Operation::AddStyle { look } => {
            for part in [&look.font, &look.fill, &look.border, &look.alignment, &look.protection] {
                match part {
                    None => w.u8(0),
                    Some(object) => {
                        w.u8(1);
                        write_object(w, object, keys)?;
                    }
                }
            }
            match &look.number_format {
                None => w.u8(0),
                Some(code) => {
                    w.u8(1);
                    w.text(code);
                }
            }
            // R226: the named style it is based on, or 0.
            write_id(w, look.based_on.map(|id| id.0))?;
        }
        Operation::AddNamedStyle { name, look } => {
            w.text(name);
            write_id(w, Some(look.0))?;
        }
        Operation::SetNamedStyle { style, name, look } => {
            write_id(w, Some(style.0))?;
            w.text(name);
            write_id(w, Some(look.0))?;
        }
        Operation::RemoveNamedStyle { style } => write_id(w, Some(style.0))?,
        Operation::AddValidation { object } => write_object(w, object, keys)?,
    }
    Ok(())
}

/// R155: a Table's filters: a count, then each one's field id, op byte
/// (`FilterOp::ALL`) and value.
pub(super) fn write_filters(w: &mut ByteWriter, filters: &[RowFilter], keys: &Keys) -> Result<(), EngineError> {
    w.count(filters.len());
    for filter in filters {
        w.u32(filter.field.0);
        w.u8(filter.op.byte());
        write_value(w, &filter.value, keys)?;
    }
    Ok(())
}

pub(super) fn read_filters(r: &mut ByteReader<'_>, keys: &mut KeyTable<'_>) -> Result<Vec<RowFilter>, EngineError> {
    // Each is at least its field id, op byte and a value's kind byte.
    let count = r.count(6)?;
    let mut filters = Vec::with_capacity(count);
    for _ in 0..count {
        let field = FieldId(r.u32()?);
        let op = FilterOp::of_byte(r.u8()?).ok_or_else(malformed)?;
        filters.push(RowFilter {
            field,
            op,
            value: read_value(r, keys)?,
        });
    }
    Ok(filters)
}
