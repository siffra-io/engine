//! R194, R197: a file's chunks read into what the document is built from.
//! Chunks of 1.0 come in their order; a chunk this reader doesn't know is
//! refused when it is must-understand and kept aside otherwise.

use crate::address::{Keys, Reference};
use crate::comments::CommentId;
use crate::error::EngineError;
use crate::file::bytes::{FileReader, damaged};
use crate::file::cells::{CellIn, LanesIn, read_formulas};
use crate::file::container::{Chunk, Framed};
use crate::file::refs::{Read, read_reference};
use crate::file::values_in::Reader;
use crate::object::Object;
use crate::slot::Slot;
use crate::styles::LookParts;

/// The chunks of 1.0, in their order (R194), with `SHET` (R218). `CELS`
/// may repeat.
pub(crate) const ORDER: [&[u8; 4]; 13] = [
    b"TEXT", b"DOCU", b"SHET", b"LOOK", b"NSTY", b"RULE", b"BLCK", b"NAME", b"CMNT", b"SETT", b"FMLA", b"CELS", b"RSLT",
];

/// A named item's content as read.
#[derive(Debug)]
pub(crate) enum NamedIn {
    Value(Slot),
    Reference(Reference),
}

/// A named style as read (R227): id, name, look, removed.
pub(crate) type NamedStyleIn = (u32, String, u32, bool);

/// One block's Grid cells as read: row, column and cell.
pub(crate) type BlockCells = Vec<(u32, u32, CellIn)>;

/// Everything a document is built from, as read.
#[derive(Debug, Default)]
pub(crate) struct Parts {
    pub(crate) next: [u64; 6],
    pub(crate) sheets: Vec<(u32, String)>,
    /// R218, R223: the sheets that are hidden, coloured or locked: id,
    /// hidden, colour, locked.
    pub(crate) sheet_states: Vec<(u32, bool, Option<String>, bool)>,
    pub(crate) looks: Vec<(u32, LookParts)>,
    pub(crate) rules: Vec<(u32, Object)>,
    pub(crate) blocks: Vec<(u64, Vec<(String, Slot)>)>,
    pub(crate) names: Vec<(u32, String, NamedIn)>,
    pub(crate) comments: Vec<(CommentId, Reference, Object)>,
    /// R227: the last named style id given, and each named style: id,
    /// name, look, removed.
    pub(crate) named_styles: Option<(u32, Vec<NamedStyleIn>)>,
    /// R224: the workbook's settings, when the file has them.
    pub(crate) settings: Option<Object>,
    pub(crate) formulas: Vec<(String, u32, u32)>,
    /// Each block's Grid cells, by column then row.
    pub(crate) cells: Vec<(u64, BlockCells)>,
    /// The raw bytes of `RSLT`, when there is one this reader can read.
    pub(crate) results: Option<Vec<u8>>,
    /// The chunks this reader doesn't know, kept (R197).
    pub(crate) unknown: Vec<Chunk>,
    /// How many known chunks held a value of a kind this reader doesn't know.
    pub(crate) newer: u32,
}

fn known(tag: &[u8; 4]) -> Option<usize> {
    ORDER.iter().position(|known| *known == tag)
}

/// Reads every chunk. The key table is the new document's.
pub(crate) fn parts(framed: &Framed, keys: &mut Keys) -> Result<Parts, EngineError> {
    let mut parts = Parts::default();
    let mut texts: Option<Read> = None;
    let mut last: Option<usize> = None;
    for chunk in &framed.chunks {
        let place = known(&chunk.tag).filter(|_| chunk.known_codec());
        let Some(place) = place else {
            if chunk.must() {
                return Err(EngineError::NewerFile);
            }
            parts.unknown.push(chunk.clone());
            continue;
        };
        // In order, and each once but `CELS` (R194).
        match last {
            Some(last) if place < last || (place == last && ORDER[place] != b"CELS") => return damaged(),
            _ => {}
        }
        if last.is_none() && place != 0 {
            return damaged();
        }
        last = Some(place);
        let raw = chunk.raw()?;
        if &chunk.tag == b"TEXT" {
            texts = Some(Read::of(&raw)?);
            continue;
        }
        if &chunk.tag == b"RSLT" {
            parts.results = Some(raw);
            continue;
        }
        let texts = texts.as_ref().ok_or(EngineError::DamagedFile)?;
        let mut reader = Reader {
            texts,
            keys,
            newer: false,
        };
        let mut r = FileReader::new(&raw);
        match &chunk.tag {
            b"DOCU" => docu(&mut r, &mut parts, &mut reader)?,
            b"SHET" => shet(&mut r, &mut parts, &mut reader)?,
            b"LOOK" => looks(&mut r, &mut parts, &mut reader)?,
            b"NSTY" => {
                let last = r.u32()?;
                let n = r.count()?;
                let mut styles = Vec::with_capacity(n);
                for _ in 0..n {
                    let id = r.u32()?;
                    let name = reader.texts.text(&mut r)?.to_string();
                    let look = r.u32()?;
                    let removed = match r.u8()? {
                        0 => false,
                        1 => true,
                        _ => return damaged(),
                    };
                    styles.push((id, name, look, removed));
                }
                parts.named_styles = Some((last, styles));
            }
            b"RULE" => {
                let n = r.count()?;
                for _ in 0..n {
                    let id = r.u32()?;
                    parts.rules.push((id, reader.object(&mut r)?));
                }
            }
            b"BLCK" => {
                let n = r.count()?;
                for _ in 0..n {
                    let id = r.var()?;
                    let count = r.count()?;
                    let mut properties = Vec::with_capacity(count);
                    for _ in 0..count {
                        let key = reader.texts.text(&mut r)?.to_string();
                        properties.push((key, reader.slot(&mut r)?));
                    }
                    parts.blocks.push((id, properties));
                }
            }
            b"NAME" => {
                let n = r.count()?;
                for _ in 0..n {
                    let id = r.u32()?;
                    let name = reader.texts.text(&mut r)?.to_string();
                    let content = match r.u8()? {
                        0 => NamedIn::Value(reader.slot(&mut r)?),
                        1 => NamedIn::Reference(read_reference(&mut r, reader.texts, reader.keys)?),
                        _ => return damaged(),
                    };
                    parts.names.push((id, name, content));
                }
            }
            b"CMNT" => {
                let n = r.count()?;
                for _ in 0..n {
                    let id = CommentId(r.u32()?);
                    let anchor = read_reference(&mut r, reader.texts, reader.keys)?;
                    parts.comments.push((id, anchor, reader.object(&mut r)?));
                }
            }
            b"SETT" => parts.settings = Some(reader.object(&mut r)?),
            b"FMLA" => {
                parts.formulas = read_formulas(&raw)?;
                r = FileReader::new(&[]);
            }
            _ => {
                cells(&raw, &mut parts, &mut reader)?;
                r = FileReader::new(&[]);
            }
        }
        r.end()?;
        if reader.newer {
            parts.newer += 1;
        }
    }
    // Every chunk of 1.0 but `CELS` and `RSLT` is there (R194).
    if last.is_none_or(|last| ORDER[last] != b"FMLA" && ORDER[last] != b"CELS" && ORDER[last] != b"RSLT")
        || texts.is_none()
    {
        return damaged();
    }
    Ok(parts)
}

fn docu(r: &mut FileReader<'_>, parts: &mut Parts, reader: &mut Reader<'_, '_>) -> Result<(), EngineError> {
    for next in &mut parts.next {
        *next = r.var()?;
    }
    let n = r.count()?;
    for _ in 0..n {
        let id = r.u32()?;
        parts.sheets.push((id, reader.texts.text(r)?.to_string()));
    }
    Ok(())
}

/// `SHET` (R218, R223). A state that says nothing, or bits this reader doesn't
/// know, is damage.
fn shet(r: &mut FileReader<'_>, parts: &mut Parts, reader: &mut Reader<'_, '_>) -> Result<(), EngineError> {
    let n = r.count()?;
    for _ in 0..n {
        let id = r.u32()?;
        let bits = r.u8()?;
        if bits == 0 || bits >= 1 << 3 {
            return damaged();
        }
        let color = if bits & 2 != 0 {
            Some(reader.texts.text(r)?.to_string())
        } else {
            None
        };
        if color.as_deref() == Some("") {
            return damaged();
        }
        parts.sheet_states.push((id, bits & 1 != 0, color, bits & 4 != 0));
    }
    Ok(())
}

fn looks(r: &mut FileReader<'_>, parts: &mut Parts, reader: &mut Reader<'_, '_>) -> Result<(), EngineError> {
    let n = r.count()?;
    for _ in 0..n {
        let id = r.u32()?;
        let bits = r.u8()?;
        if bits >= 1 << 7 {
            return damaged();
        }
        let mut part = |n: u8| -> Result<Option<Object>, EngineError> {
            if bits & (1 << n) != 0 {
                reader.object(r).map(Some)
            } else {
                Ok(None)
            }
        };
        let mut look = LookParts {
            font: part(0)?,
            fill: part(1)?,
            border: part(2)?,
            alignment: part(3)?,
            protection: part(4)?,
            number_format: None,
            based_on: None,
        };
        if bits & (1 << 5) != 0 {
            look.number_format = Some(reader.texts.text(r)?.to_string());
        }
        if bits & (1 << 6) != 0 {
            look.based_on = Some(crate::styles::NamedStyleId(r.u32()?));
        }
        parts.looks.push((id, look));
    }
    Ok(())
}

/// One `CELS` section (R196).
fn cells(raw: &[u8], parts: &mut Parts, reader: &mut Reader<'_, '_>) -> Result<(), EngineError> {
    let mut lanes = LanesIn::new(raw)?;
    for _ in 0..lanes.blocks {
        let id = lanes.shape.var()?;
        let columns = lanes.shape.count()?;
        let mut shape = Vec::with_capacity(columns);
        for _ in 0..columns {
            let column = lanes.column()?;
            let count = lanes.shape.var()? as usize;
            shape.push((column, count));
        }
        let mut cells = Vec::new();
        let mut last_column = None;
        for (column, count) in shape {
            if last_column.is_some_and(|last| column <= last) {
                return damaged();
            }
            last_column = Some(column);
            let mut row = None;
            for _ in 0..count {
                let at = lanes.row(row)?;
                row = Some(at);
                cells.push((at, column, lanes.cell(reader)?));
            }
        }
        parts.cells.push((id, cells));
    }
    lanes.end()
}
