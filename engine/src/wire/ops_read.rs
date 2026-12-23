//! R112: reading a transaction's operations back from bytes. Keys are
//! given their ids as they are read (R40).

use crate::comments::CommentId;
use crate::document::{BlockId, SheetId};
use crate::error::EngineError;
use crate::fill::FillTo;
use crate::fill_series::FillMode;
use crate::kinds::CommandKind;
use crate::names::NameId;
use crate::slot::{StyleId, ValidationId};
use crate::styles::{LookParts, NamedStyleId};
use crate::table::FieldId;
use crate::transaction::{BlockCopy, Operation, Transaction};
use crate::wire::answer::bool_byte;
use crate::wire::bytes::{ByteReader, malformed};
use crate::wire::codes::operation_of;
use crate::wire::ops::{from_one, is_block_data, read_axis, read_filters, read_id, read_named, read_slot};
use crate::wire::references::{KeyTable, read_some_address};
use crate::wire::values::{read_object, read_optional_text, read_value};

/// Reads a transaction (R112). Keys are given their ids as they are read
/// (R40), so reading needs the document's key table.
pub(crate) fn read_transaction(r: &mut ByteReader<'_>, keys: &mut KeyTable<'_>) -> Result<Transaction, EngineError> {
    // Every operation is at least its byte.
    let count = r.count(1)?;
    let mut operations = Vec::with_capacity(count);
    for _ in 0..count {
        operations.push(read_operation(r, keys)?);
    }
    Ok(Transaction::new(operations))
}

fn read_bool(r: &mut ByteReader<'_>) -> Result<bool, EngineError> {
    match r.u8()? {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(malformed()),
    }
}

pub(super) fn read_position(r: &mut ByteReader<'_>) -> Result<u32, EngineError> {
    from_one(r.u32()?)
}

fn read_operation(r: &mut ByteReader<'_>, keys: &mut KeyTable<'_>) -> Result<Operation, EngineError> {
    let kind = operation_of(r.u8()?).ok_or_else(malformed)?;
    Ok(match kind {
        CommandKind::SetValue => Operation::SetValue {
            at: read_some_address(r, keys)?,
            value: read_value(r, keys)?,
        },
        CommandKind::SetFormula => Operation::SetFormula {
            at: read_some_address(r, keys)?,
            text: r.text()?.to_string(),
        },
        CommandKind::SetProperty => {
            let at = read_some_address(r, keys)?;
            let data = is_block_data(&at, keys);
            Operation::SetProperty {
                slot: read_slot(r, keys, data)?,
                at,
            }
        }
        CommandKind::RemoveProperty => Operation::RemoveProperty {
            at: read_some_address(r, keys)?,
        },
        CommandKind::SetStyle => Operation::SetStyle {
            at: read_some_address(r, keys)?,
            style: read_id(r)?.map(StyleId),
        },
        CommandKind::SetValidation => Operation::SetValidation {
            at: read_some_address(r, keys)?,
            validation: read_id(r)?.map(ValidationId),
        },
        CommandKind::AddBlock => Operation::AddBlock,
        CommandKind::RenameBlock => Operation::RenameBlock {
            block: BlockId(r.u64()?),
            name: r.text()?.to_string(),
        },
        CommandKind::MoveBlock => Operation::MoveBlock {
            block: BlockId(r.u64()?),
            layout: read_value(r, keys)?,
        },
        CommandKind::RemoveBlock => Operation::RemoveBlock {
            block: BlockId(r.u64()?),
        },
        CommandKind::AddName => Operation::AddName {
            name: r.text()?.to_string(),
            content: read_named(r, keys)?,
        },
        CommandKind::ChangeName => Operation::ChangeName {
            name: NameId(r.u32()?),
            content: read_named(r, keys)?,
        },
        CommandKind::RenameName => Operation::RenameName {
            name: NameId(r.u32()?),
            to: r.text()?.to_string(),
        },
        CommandKind::RemoveName => Operation::RemoveName { name: NameId(r.u32()?) },
        CommandKind::AddSheet => Operation::AddSheet {
            name: r.text()?.to_string(),
        },
        CommandKind::RenameSheet => Operation::RenameSheet {
            sheet: SheetId(r.u32()?),
            name: r.text()?.to_string(),
        },
        CommandKind::RemoveSheet => Operation::RemoveSheet {
            sheet: SheetId(r.u32()?),
        },
        CommandKind::SetSheetHidden => Operation::SetSheetHidden {
            sheet: SheetId(r.u32()?),
            hidden: bool_byte(r)?,
        },
        CommandKind::SetSheetLocked => Operation::SetSheetLocked {
            sheet: SheetId(r.u32()?),
            locked: bool_byte(r)?,
        },
        CommandKind::SetSheetColor => Operation::SetSheetColor {
            sheet: SheetId(r.u32()?),
            color: read_optional_text(r)?.map(str::to_string),
        },
        CommandKind::MoveSheet => Operation::MoveSheet {
            sheet: SheetId(r.u32()?),
            to: from_one(r.u32()?)? as usize,
        },
        CommandKind::AddComment => Operation::AddComment {
            anchor: read_some_address(r, keys)?,
            message: read_object(r, keys)?,
        },
        CommandKind::AddMessage => Operation::AddMessage {
            comment: CommentId(r.u32()?),
            message: read_object(r, keys)?,
        },
        CommandKind::RemoveComment => Operation::RemoveComment {
            comment: CommentId(r.u32()?),
        },
        CommandKind::SetComment => Operation::SetComment {
            comment: CommentId(r.u32()?),
            object: read_object(r, keys)?,
        },
        CommandKind::AddNamedStyle => Operation::AddNamedStyle {
            name: r.text()?.to_string(),
            look: some_id(r).map(StyleId)?,
        },
        CommandKind::SetNamedStyle => Operation::SetNamedStyle {
            style: some_id(r).map(NamedStyleId)?,
            name: r.text()?.to_string(),
            look: some_id(r).map(StyleId)?,
        },
        CommandKind::RemoveNamedStyle => Operation::RemoveNamedStyle {
            style: some_id(r).map(NamedStyleId)?,
        },
        CommandKind::SetSettings => Operation::SetSettings {
            object: read_object(r, keys)?,
        },
        CommandKind::InsertLines | CommandKind::DeleteLines => {
            let block = BlockId(r.u64()?);
            let axis = read_axis(r)?;
            let at = read_position(r)?;
            let count = r.u32()?;
            if kind == CommandKind::InsertLines {
                Operation::InsertLines { block, axis, at, count }
            } else {
                Operation::DeleteLines { block, axis, at, count }
            }
        }
        CommandKind::InsertRows => {
            let table = read_some_address(r, keys)?;
            let at = read_position(r)? as usize;
            let count = r.count(4)?;
            let mut rows = Vec::with_capacity(count);
            for _ in 0..count {
                // Each slot is at least a kind byte and two 4-byte ids.
                let cells = r.count(9)?;
                let mut row = Vec::with_capacity(cells);
                for _ in 0..cells {
                    row.push(read_slot(r, keys, false)?);
                }
                rows.push(row);
            }
            Operation::InsertRows { table, at, rows }
        }
        CommandKind::DeleteRows => Operation::DeleteRows {
            table: read_some_address(r, keys)?,
            at: read_position(r)? as usize,
            count: r.u32()? as usize,
        },
        CommandKind::SortRows => Operation::SortRows {
            table: read_some_address(r, keys)?,
            field: FieldId(r.u32()?),
            descending: read_bool(r)?,
        },
        CommandKind::ReorderRows => {
            let table = read_some_address(r, keys)?;
            let count = r.count(4)?;
            let mut order = Vec::with_capacity(count);
            for _ in 0..count {
                order.push(read_position(r)? as usize);
            }
            Operation::ReorderRows { table, order }
        }
        CommandKind::CopyCells | CommandKind::MoveCells => {
            let from = BlockId(r.u64()?);
            let rows = (read_position(r)?, read_position(r)?);
            let columns = (read_position(r)?, read_position(r)?);
            let to = BlockId(r.u64()?);
            let at = (read_position(r)?, read_position(r)?);
            if kind == CommandKind::MoveCells {
                Operation::MoveCells {
                    from,
                    rows,
                    columns,
                    to,
                    at,
                }
            } else {
                Operation::CopyCells {
                    from,
                    rows,
                    columns,
                    to,
                    at,
                }
            }
        }
        CommandKind::SetLineStyle => Operation::SetLineStyle {
            at: read_some_address(r, keys)?,
            axis: read_axis(r)?,
            line: read_position(r)?,
            style: read_id(r)?.map(StyleId),
        },
        CommandKind::SetLineSize => {
            let at = read_some_address(r, keys)?;
            let axis = read_axis(r)?;
            let line = read_position(r)?;
            let present = read_bool(r)?;
            let units = r.u32()?;
            Operation::SetLineSize {
                at,
                axis,
                line,
                size: present.then_some(units),
            }
        }
        CommandKind::AddStyle => {
            let mut parts = [None, None, None, None, None];
            for part in &mut parts {
                if read_bool(r)? {
                    *part = Some(read_object(r, keys)?);
                }
            }
            let [font, fill, border, alignment, protection] = parts;
            let number_format = if read_bool(r)? {
                Some(r.text()?.to_string())
            } else {
                None
            };
            Operation::AddStyle {
                look: LookParts {
                    font,
                    fill,
                    border,
                    alignment,
                    protection,
                    number_format,
                    based_on: read_id(r)?.map(NamedStyleId),
                },
            }
        }
        CommandKind::AddValidation => Operation::AddValidation {
            object: read_object(r, keys)?,
        },
        CommandKind::CopyBlock => Operation::CopyBlock {
            block: BlockId(r.u64()?),
            name: r.text()?.to_string(),
            layout: read_value(r, keys)?,
        },
        CommandKind::Fill => Operation::Fill {
            block: BlockId(r.u64()?),
            rows: (read_position(r)?, read_position(r)?),
            columns: (read_position(r)?, read_position(r)?),
            to: match r.u8()? {
                0 => FillTo::Down,
                1 => FillTo::Up,
                2 => FillTo::Right,
                3 => FillTo::Left,
                _ => return Err(malformed()),
            },
            count: r.u32()?,
            mode: match r.u8()? {
                0 => FillMode::Copy,
                1 => FillMode::Series,
                2 => FillMode::SeriesFromOne,
                _ => return Err(malformed()),
            },
        },
        CommandKind::CopyBlocks => {
            // Each copy is at least an id, a text id and a value's tag.
            let count = r.count(8 + 4 + 1)?;
            let mut copies = Vec::with_capacity(count);
            for _ in 0..count {
                copies.push(BlockCopy {
                    block: BlockId(r.u64()?),
                    name: r.text()?.to_string(),
                    layout: read_value(r, keys)?,
                });
            }
            Operation::CopyBlocks { copies }
        }
        CommandKind::InsertField => Operation::InsertField {
            table: read_some_address(r, keys)?,
            at: read_position(r)? as usize,
            name: r.text()?.to_string(),
        },
        CommandKind::DeleteFields => {
            let table = read_some_address(r, keys)?;
            let count = r.count(4)?;
            let mut fields = Vec::with_capacity(count);
            for _ in 0..count {
                fields.push(FieldId(r.u32()?));
            }
            Operation::DeleteFields { table, fields }
        }
        CommandKind::RenameProperty => Operation::RenameProperty {
            at: read_some_address(r, keys)?,
            name: r.text()?.to_string(),
        },
        CommandKind::RenameField => Operation::RenameField {
            table: read_some_address(r, keys)?,
            field: FieldId(r.u32()?),
            name: r.text()?.to_string(),
        },
        CommandKind::MoveField => Operation::MoveField {
            table: read_some_address(r, keys)?,
            field: FieldId(r.u32()?),
            to: read_position(r)? as usize,
        },
        CommandKind::InsertItems => {
            let list = read_some_address(r, keys)?;
            let at = read_position(r)? as usize;
            // Each slot is at least a kind byte and two 4-byte ids.
            let count = r.count(9)?;
            let mut items = Vec::with_capacity(count);
            for _ in 0..count {
                items.push(read_slot(r, keys, false)?);
            }
            Operation::InsertItems { list, at, items }
        }
        CommandKind::SetLineValidation => Operation::SetLineValidation {
            at: read_some_address(r, keys)?,
            axis: read_axis(r)?,
            line: read_position(r)?,
            validation: read_id(r)?.map(ValidationId),
        },
        CommandKind::SetFilters => Operation::SetFilters {
            table: read_some_address(r, keys)?,
            filters: read_filters(r, keys)?,
        },
        CommandKind::SetFieldFormula => Operation::SetFieldFormula {
            table: read_some_address(r, keys)?,
            field: FieldId(r.u32()?),
            text: read_optional_text(r)?.map(str::to_string),
        },
        CommandKind::DeleteItems => Operation::DeleteItems {
            list: read_some_address(r, keys)?,
            at: read_position(r)? as usize,
            count: r.u32()? as usize,
        },
        // Not operations: these are messages of their own (R112).
        _ => return Err(malformed()),
    })
}

/// An id that has to be there: 0 isn't one.
fn some_id(r: &mut ByteReader<'_>) -> Result<u32, EngineError> {
    read_id(r)?.ok_or(EngineError::OutOfRange)
}
