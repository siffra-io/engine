//! R107, R112: the parts of an answer to a change: the changed list and
//! the ids the adding operations made.

use crate::address::Keys;
use crate::comments::CommentId;
use crate::document::{BlockId, SheetId};
use crate::error::EngineError;
use crate::graph::Rect;
use crate::names::NameId;
use crate::record::Changed;
use crate::slot::{StyleId, ValidationId};
use crate::transaction::Made;
use crate::wire::bytes::{ByteReader, ByteWriter, malformed};
use crate::wire::codes::made;
use crate::wire::ops::{one, write_some_address};
use crate::wire::ops_read::read_position;
use crate::wire::references::{KeyTable, read_some_address};

/// Writes the changed list (R107, R112): blocks; cell rectangles by the
/// address of their Grid, rows then columns, first and last, from 1;
/// property paths; sheets; comments.
pub(crate) fn write_changed(w: &mut ByteWriter, changed: &Changed, keys: &Keys) {
    w.count(changed.blocks.len());
    for block in &changed.blocks {
        w.u64(block.0);
    }
    w.count(changed.cells.len());
    for (grid, rect) in &changed.cells {
        write_some_address(w, grid, keys);
        for line in [rect.rows.0, rect.rows.1, rect.columns.0, rect.columns.1] {
            w.u32(one(line));
        }
    }
    w.count(changed.properties.len());
    for path in &changed.properties {
        write_some_address(w, path, keys);
    }
    w.count(changed.sheets.len());
    for sheet in &changed.sheets {
        w.u32(sheet.0);
    }
    w.count(changed.comments.len());
    for comment in &changed.comments {
        w.u32(comment.0);
    }
    w.u8(workbook_flags(changed));
}

/// R224, R227: what changed of the workbook's own: bit 0 its settings,
/// bit 1 its named styles.
fn workbook_flags(changed: &Changed) -> u8 {
    u8::from(changed.settings) | u8::from(changed.named_styles) << 1
}

/// Reads a changed list. Whether the work finished is the answer's status
/// (`ok` or `timeout`, R90), so `done` comes from there.
pub(crate) fn read_changed(
    r: &mut ByteReader<'_>,
    keys: &mut KeyTable<'_>,
    done: bool,
) -> Result<Changed, EngineError> {
    let mut changed = Changed {
        done,
        ..Changed::default()
    };
    for _ in 0..r.count(8)? {
        changed.blocks.insert(BlockId(r.u64()?));
    }
    for _ in 0..r.count(17)? {
        let grid = read_some_address(r, keys)?;
        let rows = (read_position(r)?, read_position(r)?);
        let columns = (read_position(r)?, read_position(r)?);
        changed.cells.push((grid, Rect { rows, columns }));
    }
    for _ in 0..r.count(1)? {
        changed.properties.insert(read_some_address(r, keys)?);
    }
    for _ in 0..r.count(4)? {
        changed.sheets.insert(SheetId(r.u32()?));
    }
    for _ in 0..r.count(4)? {
        changed.comments.insert(CommentId(r.u32()?));
    }
    let flags = r.u8()?;
    if flags > 3 {
        return Err(EngineError::InvalidShape);
    }
    changed.settings = flags & 1 != 0;
    changed.named_styles = flags & 2 != 0;
    Ok(changed)
}

/// Writes the ids the adding operations made, in order (R112): a kind byte
/// and 8 bytes each.
pub(crate) fn write_made(w: &mut ByteWriter, ids: &[Made]) {
    w.count(ids.len());
    for id in ids {
        let (byte, number) = match *id {
            Made::Block(id) => (made::BLOCK, id.0),
            Made::Name(id) => (made::NAME, u64::from(id.0)),
            Made::Sheet(id) => (made::SHEET, u64::from(id.0)),
            Made::Comment(id) => (made::COMMENT, u64::from(id.0)),
            Made::Style(id) => (made::STYLE, u64::from(id.0)),
            Made::Validation(id) => (made::VALIDATION, u64::from(id.0)),
            Made::Field(id) => (made::FIELD, u64::from(id.0)),
            Made::NamedStyle(id) => (made::NAMED_STYLE, u64::from(id.0)),
        };
        w.u8(byte);
        w.u64(number);
    }
}

pub(crate) fn read_made(r: &mut ByteReader<'_>) -> Result<Vec<Made>, EngineError> {
    let count = r.count(9)?;
    let mut ids = Vec::with_capacity(count);
    for _ in 0..count {
        let byte = r.u8()?;
        let number = r.u64()?;
        let small = || u32::try_from(number).map_err(|_| malformed());
        ids.push(match byte {
            made::BLOCK => Made::Block(BlockId(number)),
            made::NAME => Made::Name(NameId(small()?)),
            made::SHEET => Made::Sheet(SheetId(small()?)),
            made::COMMENT => Made::Comment(CommentId(small()?)),
            made::STYLE => Made::Style(StyleId(small()?)),
            made::VALIDATION => Made::Validation(ValidationId(small()?)),
            made::NAMED_STYLE => Made::NamedStyle(crate::styles::NamedStyleId(small()?)),
            made::FIELD => Made::Field(crate::table::FieldId(small()?)),
            _ => return Err(malformed()),
        });
    }
    Ok(ids)
}
