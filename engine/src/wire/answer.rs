//! R112: what each of the six questions answers, typed, and its bytes. The
//! window's answer is in `window.rs`.

use crate::address::{Address, Keys, Reference, Step};
use crate::error::EngineError;
use crate::graph::Rect;
use crate::kinds::ErrorKind;
use crate::slot::ValidationId;
use crate::table::FieldId;
use crate::value::{Reason, Value};
use crate::wire::bytes::{ByteReader, ByteWriter, malformed};
use crate::wire::codes::{QuestionKind, error_byte, error_of, read_status, write_status};
use crate::wire::outline::{Outline, read_outline, write_outline};
use crate::wire::references::{
    KeyTable, read_address, read_reference, read_shape, write_address, write_reference, write_shape,
};
use crate::wire::values::{read_lone, read_optional_text, read_reason, write_lone, write_optional_text, write_reason};
use crate::wire::window::{Window, read_window, write_window};

/// An address in the reference shape, with a range's last position.
pub(crate) type Located = Option<(Address, Option<Step>)>;

/// One answer to one question (R112).
#[derive(Clone, Debug)]
pub enum Answer {
    Outline(Outline),
    Window(Window),
    CellInfo(CellInfo),
    Resolve(Resolved),
    /// One value, with its flags byte (`codes::flag`), and each trial
    /// value's slot flags and validation (R160).
    Evaluate(Evaluation),
    Find(Vec<Match>),
    /// Where a validation sits, as ranges (R147).
    Uses(Vec<Located>),
    /// R227: the slots, then the rows, columns and fields, whose look is
    /// based on a named style.
    NamedStyleUses {
        slots: u64,
        lines: u64,
    },
}

impl Answer {
    pub const fn kind(&self) -> QuestionKind {
        match self {
            Answer::Outline(_) => QuestionKind::Outline,
            Answer::Window(_) => QuestionKind::Window,
            Answer::CellInfo(_) => QuestionKind::CellInfo,
            Answer::Resolve(_) => QuestionKind::Resolve,
            Answer::Evaluate(_) => QuestionKind::Evaluate,
            Answer::Find(_) => QuestionKind::Find,
            Answer::Uses(_) => QuestionKind::Uses,
            Answer::NamedStyleUses { .. } => QuestionKind::NamedStyleUses,
        }
    }
}

/// An evaluate answer (R112, R160).
#[derive(Clone, Debug)]
pub struct Evaluation {
    pub flags: u8,
    pub value: Value,
    /// Each override's slot flags and validation, in order (R158, R160).
    pub overrides: Vec<(u8, Option<ValidationId>)>,
}

/// Cell info (R112).
#[derive(Clone, Debug, Default)]
pub struct CellInfo {
    pub formula: Option<String>,
    /// Each reference in the formula text.
    pub references: Vec<Spanned>,
    pub error: Option<ErrorDetail>,
    /// The spill's rectangle and whether it is drawn (R84, R85).
    pub spill: Option<(Rect, bool)>,
    /// The slot's flags, as the window's flags lane (`codes::flag`, R158).
    pub flags: u8,
    /// The validation that applies to the slot: its own, else its line's or
    /// field's (R146, R158).
    pub validation: Option<ValidationId>,
}

/// One reference in formula text: its span in UTF-16 units, as the page's
/// strings count, and what it resolves to now.
#[derive(Clone, Debug)]
pub struct Spanned {
    pub start: u32,
    pub end: u32,
    pub status: u8,
    pub shape: Located,
    /// R236: the pieces of a list of fields, each by its two end fields;
    /// empty for every other reference.
    pub pieces: Vec<(FieldId, FieldId)>,
}

/// Where an error started, a cycle's slots or a blocked spill's cells, the
/// unbound names a formula holds, and why with the trace (R141).
#[derive(Clone, Debug)]
pub struct ErrorDetail {
    pub kind: ErrorKind,
    pub origin: Option<Address>,
    pub addresses: Vec<Address>,
    pub names: Vec<String>,
    pub reason: Option<Reason>,
    /// The slots from this one back to where the error started.
    pub trace: Vec<Address>,
    /// Whether steps were left out before the start.
    pub cut: bool,
}

/// Resolve (R112): a status, what it points at, the shape and the size.
#[derive(Clone, Debug)]
pub struct Resolved {
    pub status: u8,
    pub points_at: u8,
    pub shape: Located,
    /// R236: the pieces of a list of fields, each by its two end fields;
    /// empty for every other reference.
    pub pieces: Vec<(FieldId, FieldId)>,
    pub rows: u32,
    pub columns: u32,
}

/// One find match (R112): where, the text it was found in, and the span in
/// UTF-16 units.
#[derive(Clone, Debug)]
pub struct Match {
    pub at: Address,
    pub text: String,
    pub start: u32,
    pub end: u32,
}

/// A resolved reference's shape: a list of fields under range end 6 (R236),
/// anything else as it is.
fn write_resolved_shape(w: &mut ByteWriter, shape: &Located, pieces: &[(FieldId, FieldId)], keys: &Keys) {
    match shape {
        Some((address, Some(Step::Field(_, last)))) if !pieces.is_empty() => {
            crate::wire::references::write_list(w, address.root, &address.path, *last, pieces, keys)
        }
        _ => write_some_shape(w, shape, keys),
    }
}

pub(crate) fn write_some_shape(w: &mut ByteWriter, shape: &Located, keys: &Keys) {
    match shape {
        None => write_address(w, None, keys),
        Some((address, to)) => write_shape(w, address.root, &address.path, *to, keys),
    }
}

fn write_rect(w: &mut ByteWriter, rect: Rect) {
    for line in [rect.rows.0, rect.rows.1, rect.columns.0, rect.columns.1] {
        w.u32(line.saturating_add(1));
    }
}

fn read_rect(r: &mut ByteReader<'_>) -> Result<Rect, EngineError> {
    let mut lines = [0u32; 4];
    for line in &mut lines {
        *line = r.u32()?.checked_sub(1).ok_or_else(malformed)?;
    }
    Ok(Rect {
        rows: (lines[0], lines[1]),
        columns: (lines[2], lines[3]),
    })
}

pub(super) fn write_fields(w: &mut ByteWriter, fields: &[(FieldId, String)]) {
    w.count(fields.len());
    for (id, name) in fields {
        w.u32(id.0);
        w.text(name);
    }
}

pub(crate) fn read_fields(r: &mut ByteReader<'_>) -> Result<Vec<(FieldId, String)>, EngineError> {
    let count = r.count(8)?;
    let mut fields = Vec::with_capacity(count);
    for _ in 0..count {
        let id = FieldId(r.u32()?);
        fields.push((id, r.text()?.to_string()));
    }
    Ok(fields)
}

pub(super) fn write_anchor(w: &mut ByteWriter, anchor: &Result<Reference, EngineError>, keys: &Keys) {
    let mark = w.mark();
    write_status(w, Ok(()));
    let written = anchor
        .as_ref()
        .map_err(|e| *e)
        .and_then(|reference| write_reference(w, reference, keys));
    if let Err(error) = written {
        w.truncate(mark);
        write_status(w, Err(error));
    }
}

pub(super) fn read_anchor(
    r: &mut ByteReader<'_>,
    keys: &mut KeyTable<'_>,
) -> Result<Result<Reference, EngineError>, EngineError> {
    Ok(match read_status(r)? {
        Ok(()) => Ok(read_reference(r, keys)?),
        Err(error) => Err(error),
    })
}

pub(super) fn bool_byte(r: &mut ByteReader<'_>) -> Result<bool, EngineError> {
    match r.u8()? {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(malformed()),
    }
}

/// Writes one answer's content, after its status (R112).
pub(crate) fn write_answer(w: &mut ByteWriter, told: &Answer, keys: &Keys) -> Result<(), EngineError> {
    match told {
        Answer::Outline(outline) => write_outline(w, outline, keys)?,
        Answer::Window(window) => write_window(w, window, keys)?,
        Answer::CellInfo(info) => {
            write_optional_text(w, info.formula.as_deref());
            w.count(info.references.len());
            for spanned in &info.references {
                w.u32(spanned.start);
                w.u32(spanned.end);
                w.u8(spanned.status);
                write_resolved_shape(w, &spanned.shape, &spanned.pieces, keys);
            }
            match &info.error {
                None => w.u8(0),
                Some(detail) => {
                    w.u8(1);
                    w.u8(error_byte(detail.kind));
                    write_address(w, detail.origin.as_ref(), keys);
                    w.count(detail.addresses.len());
                    for address in &detail.addresses {
                        write_address(w, Some(address), keys);
                    }
                    w.count(detail.names.len());
                    for name in &detail.names {
                        w.text(name);
                    }
                    write_reason(w, detail.reason.as_ref(), keys)?;
                    w.count(detail.trace.len());
                    w.u8(u8::from(detail.cut));
                    for address in &detail.trace {
                        write_address(w, Some(address), keys);
                    }
                }
            }
            match info.spill {
                None => w.u8(0),
                Some((rect, drawn)) => {
                    w.u8(1);
                    write_rect(w, rect);
                    w.u8(u8::from(drawn));
                }
            }
            w.u8(info.flags);
            w.u32(info.validation.map_or(0, |id| id.0));
        }
        Answer::Resolve(resolved) => {
            w.u8(resolved.status);
            w.u8(resolved.points_at);
            write_resolved_shape(w, &resolved.shape, &resolved.pieces, keys);
            w.u32(resolved.rows);
            w.u32(resolved.columns);
        }
        Answer::Evaluate(evaluated) => {
            write_lone(w, evaluated.flags, &evaluated.value, keys)?;
            w.count(evaluated.overrides.len());
            for (flags, validation) in &evaluated.overrides {
                w.u8(*flags);
                w.u32(validation.map_or(0, |id| id.0));
            }
        }
        Answer::Find(matches) => {
            w.count(matches.len());
            for found in matches {
                write_address(w, Some(&found.at), keys);
                w.text(&found.text);
                w.u32(found.start);
                w.u32(found.end);
            }
        }
        Answer::Uses(ranges) => {
            w.count(ranges.len());
            for range in ranges {
                write_some_shape(w, range, keys);
            }
        }
        Answer::NamedStyleUses { slots, lines } => {
            w.u64(*slots);
            w.u64(*lines);
        }
    }
    Ok(())
}

/// Reads one answer's content, after its status (R112).
pub(crate) fn read_answer(
    r: &mut ByteReader<'_>,
    question: QuestionKind,
    keys: &mut KeyTable<'_>,
) -> Result<Answer, EngineError> {
    Ok(match question {
        QuestionKind::Outline => Answer::Outline(read_outline(r, keys)?),
        QuestionKind::Window => Answer::Window(read_window(r, keys)?),
        QuestionKind::CellInfo => {
            let formula = read_optional_text(r)?.map(str::to_string);
            let count = r.count(10)?;
            let mut references = Vec::with_capacity(count);
            for _ in 0..count {
                let (start, end, status) = (r.u32()?, r.u32()?, r.u8()?);
                let (shape, pieces) = crate::wire::references::read_shape_pieces(r, keys)?;
                references.push(Spanned {
                    start,
                    end,
                    status,
                    shape,
                    pieces,
                });
            }
            let error = if bool_byte(r)? {
                let kind = error_of(r.u8()?).ok_or_else(malformed)?;
                let origin = read_address(r, keys)?;
                let mut addresses = Vec::new();
                for _ in 0..r.count(1)? {
                    addresses.push(read_address(r, keys)?.ok_or_else(malformed)?);
                }
                let mut names = Vec::new();
                for _ in 0..r.count(4)? {
                    names.push(r.text()?.to_string());
                }
                let reason = read_reason(r, keys)?;
                let count = r.count(1)?;
                let cut = bool_byte(r)?;
                let mut trace = Vec::with_capacity(count);
                for _ in 0..count {
                    trace.push(read_address(r, keys)?.ok_or_else(malformed)?);
                }
                Some(ErrorDetail {
                    kind,
                    origin,
                    addresses,
                    names,
                    reason,
                    trace,
                    cut,
                })
            } else {
                None
            };
            let spill = if bool_byte(r)? {
                let rect = read_rect(r)?;
                Some((rect, bool_byte(r)?))
            } else {
                None
            };
            let flags = r.u8()?;
            let validation = Some(r.u32()?).filter(|&id| id != 0).map(ValidationId);
            Answer::CellInfo(CellInfo {
                formula,
                references,
                error,
                spill,
                flags,
                validation,
            })
        }
        QuestionKind::Resolve => {
            let (status, points_at) = (r.u8()?, r.u8()?);
            let (shape, pieces) = crate::wire::references::read_shape_pieces(r, keys)?;
            Answer::Resolve(Resolved {
                status,
                points_at,
                shape,
                pieces,
                rows: r.u32()?,
                columns: r.u32()?,
            })
        }
        QuestionKind::Evaluate => {
            let (flags, value) = read_lone(r, keys)?;
            let mut overrides = Vec::new();
            for _ in 0..r.count(5)? {
                let flags = r.u8()?;
                overrides.push((flags, Some(r.u32()?).filter(|&id| id != 0).map(ValidationId)));
            }
            Answer::Evaluate(Evaluation {
                flags,
                value,
                overrides,
            })
        }
        QuestionKind::Find => {
            let count = r.count(13)?;
            let mut matches = Vec::with_capacity(count);
            for _ in 0..count {
                let at = read_address(r, keys)?.ok_or_else(malformed)?;
                let text = r.text()?.to_string();
                matches.push(Match {
                    at,
                    text,
                    start: r.u32()?,
                    end: r.u32()?,
                });
            }
            Answer::Find(matches)
        }
        QuestionKind::Uses => {
            // Each range is at least a root byte, its id and a step count.
            let count = r.count(10)?;
            let mut ranges = Vec::with_capacity(count);
            for _ in 0..count {
                ranges.push(Some(read_shape(r, keys)?.ok_or_else(malformed)?));
            }
            Answer::Uses(ranges)
        }
        QuestionKind::NamedStyleUses => Answer::NamedStyleUses {
            slots: r.u64()?,
            lines: r.u64()?,
        },
    })
}
