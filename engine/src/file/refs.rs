//! R194: the file's texts, addresses and references. Every text is an id in
//! `TEXT`; an address is its root and steps, keys by their text, positions
//! from 1; a reference adds its range part and its deleted mark.

use std::collections::HashMap;

use crate::address::{Address, Keys, Reference, Root, Step};
use crate::document::BlockId;
use crate::error::EngineError;
use crate::file::bytes::{FileReader, FileWriter, damaged};
use crate::formula::{Bracket, Coord, Extent, RangePart};
use crate::names::NameId;
use crate::table::FieldId;

/// The texts being written, each once, in the order first used.
#[derive(Default)]
pub(crate) struct Texts {
    ids: HashMap<String, u32>,
    pub(crate) list: Vec<String>,
}

impl Texts {
    pub(crate) fn id(&mut self, text: &str) -> u32 {
        if let Some(&id) = self.ids.get(text) {
            return id;
        }
        let id = self.list.len() as u32;
        self.list.push(text.to_string());
        self.ids.insert(text.to_string(), id);
        id
    }

    pub(crate) fn text(&mut self, out: &mut FileWriter, text: &str) {
        let id = self.id(text);
        out.var(id.into());
    }

    /// The `TEXT` chunk's bytes.
    pub(crate) fn chunk(&self) -> Vec<u8> {
        let mut out = FileWriter::default();
        out.count(self.list.len());
        for text in &self.list {
            out.blob(text.as_bytes());
        }
        out.bytes
    }
}

/// The texts as read from `TEXT`.
pub(crate) struct Read {
    pub(crate) texts: Vec<String>,
}

impl Read {
    pub(crate) fn of(raw: &[u8]) -> Result<Read, EngineError> {
        let mut r = FileReader::new(raw);
        let n = r.count()?;
        let mut texts = Vec::with_capacity(n);
        for _ in 0..n {
            texts.push(r.text()?.to_string());
        }
        r.end()?;
        Ok(Read { texts })
    }

    pub(crate) fn text<'a>(&'a self, r: &mut FileReader<'_>) -> Result<&'a str, EngineError> {
        let id = usize::try_from(r.var()?).map_err(|_| EngineError::DamagedFile)?;
        self.texts.get(id).map(String::as_str).ok_or(EngineError::DamagedFile)
    }
}

/// A position from 0 written from 1 (R194).
pub(crate) fn position(out: &mut FileWriter, at: u32) {
    out.var(u64::from(at) + 1);
}

pub(crate) fn read_position(r: &mut FileReader<'_>) -> Result<u32, EngineError> {
    r.u32()?.checked_sub(1).ok_or(EngineError::DamagedFile)
}

pub(crate) fn address(out: &mut FileWriter, texts: &mut Texts, keys: &Keys, at: &Address) {
    match at.root {
        Root::Block(BlockId(id)) => {
            out.u8(1);
            out.var(id);
        }
        Root::Name(NameId(id)) => {
            out.u8(2);
            out.var(id.into());
        }
    }
    out.count(at.path.len());
    for step in &at.path {
        match *step {
            Step::Key(key) => {
                out.u8(1);
                texts.text(out, keys.spelling(key).unwrap_or_default());
            }
            Step::Item(item) => {
                out.u8(2);
                position(out, item);
            }
            Step::Element(row, column) => {
                out.u8(3);
                position(out, row);
                position(out, column);
            }
            Step::Cell(row, column) => {
                out.u8(4);
                position(out, row);
                position(out, column);
            }
            Step::Field(FieldId(field), row) => {
                out.u8(5);
                out.var(field.into());
                position(out, row);
            }
        }
    }
}

pub(crate) fn read_address(r: &mut FileReader<'_>, texts: &Read, keys: &mut Keys) -> Result<Address, EngineError> {
    let root = match r.u8()? {
        1 => Root::Block(BlockId(r.var()?)),
        2 => Root::Name(NameId(r.u32()?)),
        _ => return damaged(),
    };
    let n = r.count()?;
    let mut path = Vec::with_capacity(n);
    for _ in 0..n {
        path.push(match r.u8()? {
            1 => Step::Key(keys.intern(texts.text(r)?)),
            2 => Step::Item(read_position(r)?),
            3 => Step::Element(read_position(r)?, read_position(r)?),
            4 => Step::Cell(read_position(r)?, read_position(r)?),
            5 => Step::Field(FieldId(r.u32()?), read_position(r)?),
            _ => return damaged(),
        });
    }
    Ok(Address { root, path })
}

fn coord(out: &mut FileWriter, coord: Coord) {
    match coord {
        Coord::Absolute(at) => {
            out.u8(0);
            position(out, at);
        }
        Coord::Relative(offset) => {
            out.u8(1);
            out.signed(offset);
        }
    }
}

fn read_coord(r: &mut FileReader<'_>) -> Result<Coord, EngineError> {
    Ok(match r.u8()? {
        0 => Coord::Absolute(read_position(r)?),
        1 => Coord::Relative(r.signed()?),
        _ => return damaged(),
    })
}

fn extent(out: &mut FileWriter, extent: Extent) {
    match extent {
        Extent::Whole => out.u8(0),
        Extent::Lines(first, last) => {
            out.u8(1);
            coord(out, first);
            coord(out, last);
        }
    }
}

fn read_extent(r: &mut FileReader<'_>) -> Result<Extent, EngineError> {
    Ok(match r.u8()? {
        0 => Extent::Whole,
        1 => Extent::Lines(read_coord(r)?, read_coord(r)?),
        _ => return damaged(),
    })
}

fn bracket(out: &mut FileWriter, bracket: Bracket) {
    match bracket {
        Bracket::One(at) => {
            out.u8(0);
            position(out, at);
        }
        Bracket::Span(first, last) => {
            out.u8(1);
            position(out, first);
            position(out, last);
        }
    }
}

fn read_bracket(r: &mut FileReader<'_>) -> Result<Bracket, EngineError> {
    Ok(match r.u8()? {
        0 => Bracket::One(read_position(r)?),
        1 => Bracket::Span(read_position(r)?, read_position(r)?),
        _ => return damaged(),
    })
}

/// A reference (R194): its address, its range part (0 none, 1 Grid cells,
/// 2 items, 3 Array elements, 4 a field's rows, 5 a spill, 6 the rows of a
/// range of fields, R235, 7 the rows of a list of fields, R236), then 1
/// when it is marked deleted.
pub(crate) fn reference(out: &mut FileWriter, texts: &mut Texts, keys: &Keys, reference: &Reference) {
    address(out, texts, keys, &reference.target);
    match reference.range.as_ref() {
        None => out.u8(0),
        Some(&RangePart::Cells { rows, columns }) => {
            out.u8(1);
            extent(out, rows);
            extent(out, columns);
        }
        Some(&RangePart::Items(first, last)) => {
            out.u8(2);
            position(out, first);
            position(out, last);
        }
        Some(&RangePart::Elements(rows, columns)) => {
            out.u8(3);
            bracket(out, rows);
            bracket(out, columns);
        }
        Some(&RangePart::Rows(FieldId(field), rows)) => {
            out.u8(4);
            out.var(field.into());
            match rows {
                None => out.u8(0),
                Some((first, last)) => {
                    out.u8(1);
                    position(out, first);
                    position(out, last);
                }
            }
        }
        Some(RangePart::Spill) => out.u8(5),
        Some(&RangePart::Fields(FieldId(first), FieldId(last), rows)) => {
            out.u8(6);
            out.var(first.into());
            out.var(last.into());
            match rows {
                None => out.u8(0),
                Some((a, b)) => {
                    out.u8(1);
                    position(out, a);
                    position(out, b);
                }
            }
        }
        Some(RangePart::List(pieces, rows)) => {
            out.u8(7);
            out.count(pieces.len());
            for (FieldId(first), FieldId(last)) in pieces.iter() {
                out.var((*first).into());
                out.var((*last).into());
            }
            match *rows {
                None => out.u8(0),
                Some((a, b)) => {
                    out.u8(1);
                    position(out, a);
                    position(out, b);
                }
            }
        }
    }
    out.u8(u8::from(reference.deleted));
}

pub(crate) fn read_reference(r: &mut FileReader<'_>, texts: &Read, keys: &mut Keys) -> Result<Reference, EngineError> {
    let target = read_address(r, texts, keys)?;
    let range = match r.u8()? {
        0 => None,
        1 => Some(RangePart::Cells {
            rows: read_extent(r)?,
            columns: read_extent(r)?,
        }),
        2 => Some(RangePart::Items(read_position(r)?, read_position(r)?)),
        3 => Some(RangePart::Elements(read_bracket(r)?, read_bracket(r)?)),
        4 => {
            let field = FieldId(r.u32()?);
            let rows = match r.u8()? {
                0 => None,
                1 => Some((read_position(r)?, read_position(r)?)),
                _ => return damaged(),
            };
            Some(RangePart::Rows(field, rows))
        }
        5 => Some(RangePart::Spill),
        6 => {
            let (first, last) = (FieldId(r.u32()?), FieldId(r.u32()?));
            let rows = match r.u8()? {
                0 => None,
                1 => Some((read_position(r)?, read_position(r)?)),
                _ => return damaged(),
            };
            Some(RangePart::Fields(first, last, rows))
        }
        7 => {
            let count = r.count()?;
            if count < 2 {
                return damaged();
            }
            let mut pieces = Vec::new();
            for _ in 0..count {
                pieces.push((FieldId(r.u32()?), FieldId(r.u32()?)));
            }
            let rows = match r.u8()? {
                0 => None,
                1 => Some((read_position(r)?, read_position(r)?)),
                _ => return damaged(),
            };
            Some(RangePart::List(crate::shared::Shared::new(pieces), rows))
        }
        _ => return damaged(),
    };
    let deleted = match r.u8()? {
        0 => false,
        1 => true,
        _ => return damaged(),
    };
    Ok(Reference { target, range, deleted })
}
