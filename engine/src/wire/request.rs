//! R110, R112: a request as the page sends it, typed, and its bytes. One
//! request is one message: its kind in the header, and one section per
//! question (an ask) or one section of part 0 (everything else).

use crate::address::{Address, Keys};
use crate::document::BlockId;
use crate::error::EngineError;
use crate::slot::ValidationId;
use crate::transaction::Transaction;
use crate::value::Value;
use crate::wire::bytes::{ByteReader, ByteWriter, malformed};
use crate::wire::codes::{MessageKind, QuestionKind, find, lane};
use crate::wire::ops::write_transaction;
use crate::wire::ops_read::read_transaction;
use crate::wire::references::{KeyTable, read_address, read_some_address, write_address};
use crate::wire::values::{read_value, write_value};

/// One question of an ask (R112).
#[derive(Clone, Debug)]
pub enum Asked {
    /// Every block, name, sheet, style, validation and comment anchor.
    Outline,
    /// The cells of one block in view.
    Window(WindowAsk),
    /// One slot's formula, references, error detail and spill.
    CellInfo(Address),
    /// Reference text and the slot it sits in.
    Resolve {
        /// The reference text.
        text: String,
        /// The slot it sits in, which relative parts are read from.
        at: Address,
    },
    /// Formula text and the slot it sits in, evaluated without saving,
    /// with trial values in some slots for the time of the question (R160).
    Evaluate {
        /// The formula text.
        text: String,
        /// The slot it sits in.
        at: Address,
        /// Trial values for some slots, used only for this question.
        overrides: Vec<(Address, Value)>,
    },
    /// Cells whose text or formula matches.
    Find(FindAsk),
    /// Where a validation sits: slots, lines and fields (R147).
    Uses(ValidationId),
    /// R227: how many slots and lines have a look based on a named style.
    NamedStyleUses(crate::styles::NamedStyleId),
}

/// The cells of one block in view (R112). Rows and columns are first and
/// last, counted from 0 here and from 1 on the wire.
#[derive(Clone, Copy, Debug)]
pub struct WindowAsk {
    /// The block.
    pub block: BlockId,
    /// First and last row.
    pub rows: (u32, u32),
    /// First and last column.
    pub columns: (u32, u32),
    /// The lanes wanted besides kinds and values (`codes::lane`).
    pub lanes: u8,
}

/// Find (R112): the text, the options (`codes::find`), and where to look:
/// a block or a slot and everything in it, or the whole document.
#[derive(Clone, Debug)]
pub struct FindAsk {
    /// The text to look for.
    pub text: String,
    /// The options, as `codes::find` bits.
    pub options: u8,
    /// A block or slot to look in, or `None` for the whole document.
    pub within: Option<Address>,
}

/// One request (R112).
#[derive(Clone, Debug)]
pub enum Request {
    /// R207: the same command and answer kind, with inputs for its new run.
    WithContext {
        /// Inputs for the run, such as the time and a random seed.
        context: crate::RecalcContext,
        /// The request itself.
        request: Box<Request>,
    },
    /// Questions, answered in order.
    Ask(Vec<Asked>),
    /// A transaction to apply as one step.
    Apply(Transaction),
    /// A sealed record, as an answer gave it.
    Undo(Vec<u8>),
    /// A sealed record, as an answer gave it.
    Redo(Vec<u8>),
    /// A file's bytes (the file format is deferred, R88).
    Open(Vec<u8>),
    /// With results or without (R198, R199).
    Save(bool),
    /// The time budget in milliseconds, or none (R90).
    SetBudget(Option<f64>),
    /// Recalculate volatile formulas.
    RecalcVolatile,
    /// R186: the paused run goes on for one more slice.
    Continue,
    /// R187: the held formula keeps going with no guard.
    KeepGoing,
    /// R187: the held formula stops with `#CALC!` (`timed_out`).
    Stop,
    /// R221: who is asking from now on.
    SetAccess(crate::locks::Access),
}

impl Request {
    /// The message kind this request is sent as.
    pub fn kind(&self) -> MessageKind {
        let mut request = self;
        while let Request::WithContext { request: inner, .. } = request {
            request = inner;
        }
        match request {
            Request::WithContext { .. } => unreachable!("unwrapped above"),
            Request::Ask(_) => MessageKind::Ask,
            Request::Apply(_) => MessageKind::Apply,
            Request::Undo(_) => MessageKind::Undo,
            Request::Redo(_) => MessageKind::Redo,
            Request::Open(_) => MessageKind::Open,
            Request::Save(_) => MessageKind::Save,
            Request::SetBudget(_) => MessageKind::SetBudget,
            Request::RecalcVolatile => MessageKind::RecalcVolatile,
            Request::Continue => MessageKind::Continue,
            Request::KeepGoing => MessageKind::KeepGoing,
            Request::Stop => MessageKind::Stop,
            Request::SetAccess(_) => MessageKind::SetAccess,
        }
    }

    pub(crate) fn recalculates(&self) -> bool {
        matches!(
            self,
            Request::Apply(_) | Request::Undo(_) | Request::Redo(_) | Request::RecalcVolatile
        )
    }
}

pub(crate) const fn asked_kind(asked: &Asked) -> QuestionKind {
    match asked {
        Asked::Outline => QuestionKind::Outline,
        Asked::Window(_) => QuestionKind::Window,
        Asked::CellInfo(_) => QuestionKind::CellInfo,
        Asked::Resolve { .. } => QuestionKind::Resolve,
        Asked::Evaluate { .. } => QuestionKind::Evaluate,
        Asked::Find(_) => QuestionKind::Find,
        Asked::Uses(_) => QuestionKind::Uses,
        Asked::NamedStyleUses(_) => QuestionKind::NamedStyleUses,
    }
}

/// A request's bytes. Writing fails only on a value the wire has no bytes
/// for (R111).
pub fn write_request(request: &Request, id: u32, keys: &Keys) -> Result<Vec<u8>, EngineError> {
    let (request, context) = match request {
        Request::WithContext { context, request } if request.recalculates() => {
            (request.as_ref(), Some(context.validate()?))
        }
        Request::WithContext { .. } => return Err(malformed()),
        request => (request, None),
    };
    let mut w = ByteWriter::new();
    let mut failed = Ok(());
    match request {
        Request::WithContext { .. } => unreachable!("unwrapped above"),
        Request::Ask(questions) => {
            for asked in questions {
                w.section(asked_kind(asked).number(), |w| {
                    if failed.is_ok() {
                        failed = write_asked(w, asked, keys);
                    }
                });
            }
        }
        Request::Apply(transaction) => {
            w.section(0, |w| failed = write_transaction(w, transaction, keys));
        }
        Request::Undo(bytes) | Request::Redo(bytes) | Request::Open(bytes) => w.section(0, |w| {
            w.count(bytes.len());
            w.bytes(bytes);
        }),
        Request::Save(results) => w.section(0, |w| w.u8(u8::from(*results))),
        Request::RecalcVolatile | Request::Continue | Request::KeepGoing | Request::Stop => w.section(0, |_| {}),
        Request::SetAccess(access) => w.section(0, |w| w.u8(access.byte())),
        Request::SetBudget(budget) => w.section(0, |w| {
            w.u8(u8::from(budget.is_some()));
            w.f64(budget.unwrap_or(0.0));
        }),
    }
    failed?;
    if let Some(context) = context {
        super::recalc_context::write(&mut w, context);
    }
    w.finish(request.kind().number(), id)
}

fn write_asked(w: &mut ByteWriter, asked: &Asked, keys: &Keys) -> Result<(), EngineError> {
    match asked {
        Asked::Outline => {}
        Asked::Window(window) => {
            w.u64(window.block.0);
            for line in [window.rows.0, window.rows.1, window.columns.0, window.columns.1] {
                w.u32(line.saturating_add(1));
            }
            w.u8(window.lanes);
        }
        Asked::CellInfo(at) => write_address(w, Some(at), keys),
        Asked::Resolve { text, at } => {
            w.text(text);
            write_address(w, Some(at), keys);
        }
        Asked::Evaluate { text, at, overrides } => {
            w.text(text);
            write_address(w, Some(at), keys);
            w.count(overrides.len());
            for (at, value) in overrides {
                write_address(w, Some(at), keys);
                write_value(w, value, keys)?;
            }
        }
        Asked::Find(ask) => {
            w.text(&ask.text);
            w.u8(ask.options);
            write_address(w, ask.within.as_ref(), keys);
        }
        Asked::Uses(id) => w.u32(id.0),
        Asked::NamedStyleUses(id) => w.u32(id.0),
    }
    Ok(())
}

/// A request read from bytes, with its id. Anything that doesn't read
/// answers `unspecified`. Keys get their ids as they are read (R40).
pub fn read_request(bytes: &[u8], keys: &mut Keys) -> Result<(u32, Request), EngineError> {
    let (header, mut body) = ByteReader::open(bytes)?;
    let kind = MessageKind::from_number(header.kind).ok_or_else(malformed)?;
    // Only `apply` gives keys their ids (gate 7).
    let mut table = if kind == MessageKind::Apply {
        KeyTable::Grow(keys)
    } else {
        KeyTable::Look(keys)
    };
    let keys = &mut table;
    let request = if kind == MessageKind::Ask {
        let mut questions = Vec::new();
        while let Some((part, mut section)) = body.section()? {
            let question = QuestionKind::from_number(part).ok_or_else(malformed)?;
            questions.push(read_asked(&mut section, question, keys)?);
            section.done()?;
        }
        Request::Ask(questions)
    } else {
        let (part, mut section) = body.section()?.ok_or_else(malformed)?;
        if part != 0 {
            return Err(malformed());
        }
        let request = match kind {
            MessageKind::Apply => Request::Apply(read_transaction(&mut section, keys)?),
            MessageKind::Undo | MessageKind::Redo | MessageKind::Open => {
                let count = section.count(1)?;
                let bytes = section.bytes(count)?.to_vec();
                match kind {
                    MessageKind::Undo => Request::Undo(bytes),
                    MessageKind::Redo => Request::Redo(bytes),
                    _ => Request::Open(bytes),
                }
            }
            MessageKind::Save => Request::Save(match section.u8()? {
                0 => false,
                1 => true,
                _ => return Err(malformed()),
            }),
            MessageKind::RecalcVolatile => Request::RecalcVolatile,
            MessageKind::Continue => Request::Continue,
            MessageKind::KeepGoing => Request::KeepGoing,
            MessageKind::Stop => Request::Stop,
            MessageKind::SetAccess => {
                Request::SetAccess(crate::locks::Access::from_byte(section.u8()?).ok_or_else(malformed)?)
            }
            MessageKind::SetBudget => {
                let on = match section.u8()? {
                    0 => false,
                    1 => true,
                    _ => return Err(malformed()),
                };
                let millis = section.f64()?;
                if on && !(millis.is_finite() && millis >= 0.0) {
                    return Err(EngineError::OutOfRange);
                }
                Request::SetBudget(on.then_some(millis))
            }
            MessageKind::Ask => unreachable!("handled above"),
        };
        section.done()?;
        if let Some((part, mut section)) = body.section()? {
            if part != 1 || !request.recalculates() {
                return Err(malformed());
            }
            let context = super::recalc_context::read(&mut section)?;
            section.done()?;
            if body.section()?.is_some() {
                return Err(malformed());
            }
            Request::WithContext {
                context,
                request: Box::new(request),
            }
        } else {
            request
        }
    };
    Ok((header.request, request))
}

fn read_asked(r: &mut ByteReader<'_>, kind: QuestionKind, keys: &mut KeyTable<'_>) -> Result<Asked, EngineError> {
    let position = |r: &mut ByteReader<'_>| r.u32()?.checked_sub(1).ok_or_else(malformed);
    Ok(match kind {
        QuestionKind::Outline => Asked::Outline,
        QuestionKind::Window => {
            let block = BlockId(r.u64()?);
            let rows = (position(r)?, position(r)?);
            let columns = (position(r)?, position(r)?);
            let lanes = r.u8()?;
            if lanes & !lane::ALL != 0 {
                return Err(malformed());
            }
            Asked::Window(WindowAsk {
                block,
                rows,
                columns,
                lanes,
            })
        }
        QuestionKind::CellInfo => Asked::CellInfo(read_some_address(r, keys)?),
        QuestionKind::Resolve | QuestionKind::Evaluate => {
            let text = r.text()?.to_string();
            let at = read_some_address(r, keys)?;
            if kind == QuestionKind::Resolve {
                Asked::Resolve { text, at }
            } else {
                let mut overrides = Vec::new();
                for _ in 0..r.count(2)? {
                    let at = read_some_address(r, keys)?;
                    overrides.push((at, read_value(r, keys)?));
                }
                Asked::Evaluate { text, at, overrides }
            }
        }
        QuestionKind::Uses => Asked::Uses(ValidationId(r.u32()?)),
        QuestionKind::NamedStyleUses => Asked::NamedStyleUses(crate::styles::NamedStyleId(r.u32()?)),
        QuestionKind::Find => {
            let text = r.text()?.to_string();
            let options = r.u8()?;
            if options & !find::ALL != 0 {
                return Err(malformed());
            }
            Asked::Find(FindAsk {
                text,
                options,
                within: read_address(r, keys)?,
            })
        }
    })
}
