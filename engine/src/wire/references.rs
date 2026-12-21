//! R111: the one reference shape: where it starts, its steps, and an
//! optional last position for a range. Positions count from 1, as in
//! display text (R44).

use crate::address::{Address, KeyId, Keys, Reference, Root, Step};
use crate::document::BlockId;
use crate::error::{EngineError, Question};
use crate::formula::{Bracket, Coord, Extent, RangePart};
use crate::names::NameId;
use crate::table::FieldId;
use crate::wire::bytes::{ByteReader, ByteWriter, malformed};
use crate::wire::codes::step;
use crate::wire::values::{from_one, one};

/// Writes an address in the reference shape, or "no address" (root byte 0).
pub(crate) fn write_address(w: &mut ByteWriter, address: Option<&Address>, keys: &Keys) {
    match address {
        None => w.u8(step::NO_ROOT),
        Some(address) => write_shape(w, address.root, &address.path, None, keys),
    }
}

/// The reference shape: where it starts, its steps, then 0, or 1 and a
/// range's last position in the last step's shape (R111).
pub(crate) fn write_shape(w: &mut ByteWriter, root: Root, path: &[Step], to: Option<Step>, keys: &Keys) {
    match root {
        Root::Block(id) => {
            w.u8(step::BLOCK);
            w.u64(id.0);
        }
        Root::Name(id) => {
            w.u8(step::NAME);
            w.u64(u64::from(id.0));
        }
    }
    w.count(path.len());
    for &one_step in path {
        write_step(w, one_step, keys);
    }
    match to {
        None => w.u8(0),
        // The spill of the last step's cell, with no last position.
        Some(SPILL_END) => w.u8(3),
        // 5: a range of fields (R235): its last field, then its last row,
        // 0 when it runs to the end.
        Some(Step::Field(field, row)) if !matches!(path.last(), Some(Step::Field(first, _)) if *first == field) => {
            w.u8(5);
            w.u32(field.0);
            w.u32(if row == OPEN { 0 } else { one(row) });
        }
        Some(last) => {
            // A part at OPEN goes as 0, under the range-end byte 2.
            let part = |position: u32| if position == OPEN { 0 } else { one(position) };
            w.u8(if last_is_open(last) { 2 } else { 1 });
            match last {
                Step::Item(item) => w.u32(part(item)),
                Step::Element(row, column) | Step::Cell(row, column) => {
                    w.u32(part(row));
                    w.u32(part(column));
                }
                Step::Field(_, row) => w.u32(part(row)),
                Step::Key(_) => {}
            }
        }
    }
}

fn write_step(w: &mut ByteWriter, one_step: Step, keys: &Keys) {
    match one_step {
        Step::Key(id) => {
            w.u8(step::KEY);
            w.text(keys.spelling(id).unwrap_or(""));
        }
        Step::Item(item) => {
            w.u8(step::ITEM);
            w.u32(one(item));
        }
        Step::Element(row, column) => {
            w.u8(step::ELEMENT);
            w.u32(one(row));
            w.u32(one(column));
        }
        Step::Cell(row, column) => {
            w.u8(step::CELL);
            w.u32(one(row));
            w.u32(one(column));
        }
        Step::Field(field, row) => {
            w.u8(step::FIELD);
            w.u32(field.0);
            w.u32(one(row));
        }
    }
}

/// Reads the reference shape: `None` for "no address", else the address and
/// a range's last position, if any (R111).
pub(crate) fn read_shape(
    r: &mut ByteReader<'_>,
    keys: &mut KeyTable<'_>,
) -> Result<Option<(Address, Option<Step>)>, EngineError> {
    Ok(read_shape_axes(r, keys)?.map(|(address, to, _, _)| (address, to)))
}

/// The reference shape with the pieces of a list of fields (R236), which
/// are empty for every other shape.
pub(crate) fn read_shape_pieces(
    r: &mut ByteReader<'_>,
    keys: &mut KeyTable<'_>,
) -> Result<(crate::wire::answer::Located, Pieces), EngineError> {
    Ok(match read_shape_axes(r, keys)? {
        Some((address, to, _, pieces)) => (Some((address, to)), pieces),
        None => (None, Vec::new()),
    })
}

/// An element range's axes under the range-end byte 4: bit 1, the rows are one position; bit 2, the columns are. A
/// clear bit is a span, even when its ends are equal.
pub(crate) mod axes {
    pub(crate) const ROWS_ONE: u8 = 1;
    pub(crate) const COLUMNS_ONE: u8 = 2;
}

/// An address, a range's last position and an element range's axes byte.
type AxesShape = (Address, Option<Step>, Option<u8>, Pieces);

/// The pieces of a list of fields (R236): each a field twice, or the two
/// ends of a range of fields.
pub(crate) type Pieces = Vec<(FieldId, FieldId)>;

/// The reference shape, with an element range's axes byte when it has one.
fn read_shape_axes(r: &mut ByteReader<'_>, keys: &mut KeyTable<'_>) -> Result<Option<AxesShape>, EngineError> {
    let root = match r.u8()? {
        step::NO_ROOT => return Ok(None),
        step::BLOCK => Root::Block(BlockId(r.u64()?)),
        step::NAME => Root::Name(NameId(u32::try_from(r.u64()?).map_err(|_| malformed())?)),
        _ => return Err(malformed()),
    };
    let count = r.count(5)?;
    let mut path = Vec::with_capacity(count);
    for _ in 0..count {
        path.push(read_step(r, keys)?);
    }
    let mut flags = None;
    let mut pieces = Vec::new();
    let to = match r.u8()? {
        0 => None,
        // 4: an element range, its axes byte, then its last position.
        4 => {
            let axes = r.u8()?;
            if axes & !(axes::ROWS_ONE | axes::COLUMNS_ONE) != 0 {
                return Err(malformed());
            }
            flags = Some(axes);
            match path.last() {
                Some(Step::Element(..)) => Some(Step::Element(from_one(r.u32()?)?, from_one(r.u32()?)?)),
                _ => return Err(malformed()),
            }
        }
        // 1: the last position. 2: a whole line or field, open to the end,
        // where a 0 part runs to the end of its line.
        end @ (1 | 2) => {
            let open = end == 2;
            let mut part = || -> Result<u32, EngineError> {
                match r.u32()? {
                    0 if open => Ok(OPEN),
                    position => from_one(position),
                }
            };
            let last = match path.last() {
                Some(Step::Item(_)) => Step::Item(part()?),
                Some(Step::Element(..)) => Step::Element(part()?, part()?),
                Some(Step::Cell(..)) => Step::Cell(part()?, part()?),
                Some(&Step::Field(field, _)) => Step::Field(field, part()?),
                _ => return Err(malformed()),
            };
            if open != last_is_open(last) {
                return Err(malformed());
            }
            Some(last)
        }
        // 5: a range of fields (R235): the last field and its last row.
        5 => match path.last() {
            Some(&Step::Field(first, _)) => {
                let field = FieldId(r.u32()?);
                if field == first {
                    return Err(malformed());
                }
                Some(Step::Field(
                    field,
                    match r.u32()? {
                        0 => OPEN,
                        row => from_one(row)?,
                    },
                ))
            }
            _ => return Err(malformed()),
        },
        // 6: a list of fields (R236): the last row, then the pieces, two or
        // more, the first one starting at the field the steps end at.
        6 => match path.last() {
            Some(&Step::Field(first, _)) => {
                let row = match r.u32()? {
                    0 => OPEN,
                    row => from_one(row)?,
                };
                let count = r.count(8)?;
                for _ in 0..count {
                    pieces.push((FieldId(r.u32()?), FieldId(r.u32()?)));
                }
                if pieces.len() < 2 || pieces[0].0 != first {
                    return Err(malformed());
                }
                Some(Step::Field(first, row))
            }
            _ => return Err(malformed()),
        },
        // 3: the spill of the cell the steps end at.
        3 => match path.last() {
            Some(Step::Cell(..)) => Some(SPILL_END),
            _ => return Err(malformed()),
        },
        _ => return Err(malformed()),
    };
    Ok(Some((Address { root, path }, to, flags, pieces)))
}

fn read_step(r: &mut ByteReader<'_>, keys: &mut KeyTable<'_>) -> Result<Step, EngineError> {
    Ok(match r.u8()? {
        step::KEY => Step::Key(intern(keys, r.text()?)),
        step::ITEM => Step::Item(from_one(r.u32()?)?),
        step::ELEMENT => Step::Element(from_one(r.u32()?)?, from_one(r.u32()?)?),
        step::CELL => Step::Cell(from_one(r.u32()?)?, from_one(r.u32()?)?),
        step::FIELD => Step::Field(FieldId(r.u32()?), from_one(r.u32()?)?),
        _ => return Err(malformed()),
    })
}

/// A range's last position that is open to the end of its line: on
/// the wire, a 0 part under the range-end byte 2.
pub(crate) const OPEN: u32 = u32::MAX;

/// A range end that is the spill of the cell the steps end at, `B3#`: the range-end byte 3, with no last position.
pub(crate) const SPILL_END: Step = Step::Key(UNKNOWN_KEY);

/// The id a key that the document doesn't have reads as when nothing may
/// be added: it reaches nothing, so the key is simply missing.
pub(crate) const UNKNOWN_KEY: KeyId = KeyId(u32::MAX);

/// How reading meets a key's text (R40, gate 7): `apply` gives a new key its
/// id; every other request only looks keys up, and leaves the key table as
/// it was.
pub(crate) enum KeyTable<'a> {
    Grow(&'a mut Keys),
    Look(&'a Keys),
}

impl KeyTable<'_> {
    pub(crate) fn id(&mut self, key: &str) -> KeyId {
        match self {
            KeyTable::Grow(keys) => keys.intern(key),
            KeyTable::Look(keys) => keys.id(key).unwrap_or(UNKNOWN_KEY),
        }
    }

    /// The key an id stands for, case-folded.
    pub(crate) fn key(&self, id: KeyId) -> Option<&str> {
        match self {
            KeyTable::Grow(keys) => keys.key(id),
            KeyTable::Look(keys) => keys.key(id),
        }
    }
}

fn intern(keys: &mut KeyTable<'_>, key: &str) -> KeyId {
    keys.id(key)
}

/// Reads an address: the reference shape with no range end (R111).
pub(crate) fn read_address(r: &mut ByteReader<'_>, keys: &mut KeyTable<'_>) -> Result<Option<Address>, EngineError> {
    match read_shape(r, keys)? {
        None => Ok(None),
        Some((address, None)) => Ok(Some(address)),
        Some((_, Some(_))) => Err(malformed()),
    }
}

/// Reads an address that must be there.
pub(crate) fn read_some_address(r: &mut ByteReader<'_>, keys: &mut KeyTable<'_>) -> Result<Address, EngineError> {
    read_address(r, keys)?.ok_or_else(malformed)
}

/// A stored reference in the shape (R50, R111): one slot, or a range as the
/// address of its first position and its last. Every reference sent comes
/// back exactly (gate 7). A whole line or field goes from its first line,
/// open to the end; a spill is its cell and the
/// range-end byte 3; a span is always a span, even of one position.
/// A deleted reference answers
/// `deleted_reference` (R42).
pub(crate) fn write_reference(w: &mut ByteWriter, reference: &Reference, keys: &Keys) -> Result<(), EngineError> {
    if reference.deleted {
        return Err(EngineError::DeletedReference);
    }
    let Some(part) = reference.range.clone() else {
        write_shape(w, reference.target.root, &reference.target.path, None, keys);
        return Ok(());
    };
    if let RangePart::List(pieces, rows) = &part {
        let (first, last) = rows.unwrap_or((0, OPEN));
        let mut path = reference.target.path.clone();
        path.push(Step::Field(pieces.first().ok_or_else(malformed)?.0, first));
        write_list(w, reference.target.root, &path, last, pieces, keys);
        return Ok(());
    }
    if part == RangePart::Spill {
        write_shape(w, reference.target.root, &reference.target.path, Some(SPILL_END), keys);
        return Ok(());
    }
    let (first, last) = range_ends(&part).ok_or(EngineError::Unspecified(Question::RangeShapes))?;
    let mut path = reference.target.path.clone();
    path.push(first);
    write_shape(w, reference.target.root, &path, Some(last), keys);
    // A span of one position on an axis reads back from byte 1 as one
    // position, so that range goes under byte 4 with its axes.
    if let (RangePart::Elements(rows, columns), Step::Element(row, column)) = (part, last)
        && [rows, columns]
            .iter()
            .any(|axis| matches!(axis, Bracket::Span(a, b) if a == b))
    {
        let one = |axis: Bracket, bit: u8| if matches!(axis, Bracket::One(_)) { bit } else { 0 };
        w.truncate(w.mark() - 9);
        w.u8(4);
        w.u8(one(rows, axes::ROWS_ONE) | one(columns, axes::COLUMNS_ONE));
        w.u32(crate::wire::values::one(row));
        w.u32(crate::wire::values::one(column));
    }
    Ok(())
}

/// The shape of a list of fields (R236): the steps end at the first piece's
/// first field and the first row, then range end 6: the last row, 0 when it
/// runs to the end, the count of pieces, and each piece's two end fields.
pub(crate) fn write_list(
    w: &mut ByteWriter,
    root: Root,
    path: &[Step],
    last: u32,
    pieces: &[(FieldId, FieldId)],
    keys: &Keys,
) {
    write_shape(w, root, path, None, keys);
    w.truncate(w.mark() - 1);
    w.u8(6);
    w.u32(if last == OPEN { 0 } else { one(last) });
    w.count(pieces.len());
    for (first, last) in pieces {
        w.u32(first.0);
        w.u32(last.0);
    }
}

/// A range part's first and last position, when the shape says it exactly.
pub(crate) fn range_ends(part: &RangePart) -> Option<(Step, Step)> {
    let lines = |extent: Extent| match extent {
        Extent::Lines(Coord::Absolute(a), Coord::Absolute(b)) => Some((a, b)),
        Extent::Whole => Some((0, OPEN)),
        Extent::Lines(..) => None,
    };
    let bracket = |bracket: Bracket| match bracket {
        Bracket::One(a) => Some((a, a)),
        Bracket::Span(a, b) => Some((a, b)),
    };
    Some(match *part {
        RangePart::Cells { rows, columns } => {
            let (r0, r1) = lines(rows)?;
            let (c0, c1) = lines(columns)?;
            (Step::Cell(r0, c0), Step::Cell(r1, c1))
        }
        RangePart::Items(a, b) => (Step::Item(a), Step::Item(b)),
        RangePart::Elements(rows, columns) => {
            let ((r0, r1), (c0, c1)) = (bracket(rows)?, bracket(columns)?);
            (Step::Element(r0, c0), Step::Element(r1, c1))
        }
        RangePart::Rows(field, Some((a, b))) => (Step::Field(field, a), Step::Field(field, b)),
        RangePart::Rows(field, None) => (Step::Field(field, 0), Step::Field(field, OPEN)),
        // R235: the two ends name the two end fields.
        RangePart::Fields(first, last, Some((a, b))) => (Step::Field(first, a), Step::Field(last, b)),
        RangePart::Fields(first, last, None) => (Step::Field(first, 0), Step::Field(last, OPEN)),
        RangePart::Spill | RangePart::List(..) => return None,
    })
}

/// A stored reference read from the shape (R50, R111). A reversed range is
/// refused with `invalid_reference` (gate 7).
pub(crate) fn read_reference(r: &mut ByteReader<'_>, keys: &mut KeyTable<'_>) -> Result<Reference, EngineError> {
    let (mut target, to, axes, pieces) = read_shape_axes(r, keys)?.ok_or_else(malformed)?;
    let Some(last) = to else {
        return Ok(Reference::new(target));
    };
    // R236: a list of fields, from range end 6.
    if !pieces.is_empty() {
        let (Some(Step::Field(_, first)), Step::Field(_, last)) = (target.path.pop(), last) else {
            return Err(malformed());
        };
        let rows = match last {
            OPEN if first == 0 => None,
            OPEN => return Err(malformed()),
            last if first <= last => Some((first, last)),
            _ => return Err(EngineError::InvalidReference),
        };
        return Ok(Reference {
            target,
            range: Some(RangePart::List(crate::shared::Shared::new(pieces), rows)),
            deleted: false,
        });
    }
    if last == SPILL_END {
        return Ok(Reference {
            target,
            range: Some(RangePart::Spill),
            deleted: false,
        });
    }
    let first = target.path.pop().ok_or_else(malformed)?;
    // An open end starts at the first line.
    let starts = |a: u32| if a == 0 { Ok(()) } else { Err(malformed()) };
    let lines = |a: u32, b: u32| -> Result<Extent, EngineError> {
        if b == OPEN {
            starts(a)?;
            Ok(Extent::Whole)
        } else {
            Ok(Extent::Lines(Coord::Absolute(a), Coord::Absolute(b)))
        }
    };
    // Under byte 1 equal ends are one position; under byte 4 the axes byte
    // says.
    let bracket = |a: u32, b: u32, bit: u8| {
        let one = match axes {
            Some(axes) => axes & bit != 0,
            None => a == b,
        };
        match one {
            true if a == b => Ok(Bracket::One(a)),
            true => Err(malformed()),
            false => Ok(Bracket::Span(a, b)),
        }
    };
    let part = match (first, last) {
        (Step::Cell(r0, c0), Step::Cell(r1, c1)) => RangePart::Cells {
            rows: lines(r0, r1)?,
            columns: lines(c0, c1)?,
        },
        // Items and elements have no open end.
        (Step::Item(_) | Step::Element(..), _) if last_is_open(last) => return Err(malformed()),
        (Step::Item(a), Step::Item(b)) => RangePart::Items(a, b),
        (Step::Element(r0, c0), Step::Element(r1, c1)) => {
            let (rows, columns) = (bracket(r0, r1, axes::ROWS_ONE)?, bracket(c0, c1, axes::COLUMNS_ONE)?);
            // Byte 4 only when byte 1 would read back differently.
            let plain = |axis: Bracket| !matches!(axis, Bracket::Span(a, b) if a == b);
            if axes.is_some() && plain(rows) && plain(columns) {
                return Err(malformed());
            }
            RangePart::Elements(rows, columns)
        }
        (Step::Field(field, a), Step::Field(last, OPEN)) => {
            starts(a)?;
            if last == field {
                RangePart::Rows(field, None)
            } else {
                RangePart::Fields(field, last, None)
            }
        }
        (Step::Field(field, a), Step::Field(last, b)) if last == field => RangePart::Rows(field, Some((a, b))),
        (Step::Field(field, a), Step::Field(last, b)) => RangePart::Fields(field, last, Some((a, b))),
        _ => return Err(malformed()),
    };
    if !crate::shift::ordered(&part) {
        return Err(EngineError::InvalidReference);
    }
    Ok(Reference {
        target,
        range: Some(part),
        deleted: false,
    })
}

/// Whether a range's last position runs to the end of a line.
fn last_is_open(last: Step) -> bool {
    match last {
        Step::Item(a) | Step::Field(_, a) => a == OPEN,
        Step::Element(a, b) | Step::Cell(a, b) => a == OPEN || b == OPEN,
        Step::Key(_) => false,
    }
}
