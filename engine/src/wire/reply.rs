//! R110, R112: an answer, typed, and its bytes. Every answer pairs with one
//! request by its id, and its kind is the request's plus `ANSWER`. Each
//! section starts with a status (`codes::write_status`).

use crate::address::Keys;
use crate::error::EngineError;
use crate::file::{OpenInfo, Saved};
use crate::record::Changed;
use crate::transaction::Made;
use crate::wire::answer::{Answer, read_answer, write_answer};
use crate::wire::bytes::{ByteReader, ByteWriter, malformed};
use crate::wire::changes::{read_changed, read_made, write_changed, write_made};
use crate::wire::codes::{ANSWER, MessageKind, QuestionKind, UNREADABLE, read_status, write_status};
use crate::wire::ops::write_some_address;
use crate::wire::references::KeyTable;
use crate::wire::references::read_some_address;

/// What a change answers (R101, R107): what changed, the sealed record for
/// undo and redo, and the ids made.
#[derive(Clone, Debug)]
pub struct Changes {
    /// Every place whose value or look changed.
    pub changed: Changed,
    /// The sealed record that undoes the change.
    pub record: Vec<u8>,
    /// The ids of what the change added.
    pub made: Vec<Made>,
}

/// One answer (R112).
#[derive(Clone, Debug)]
pub enum Reply {
    /// One answer per question, in the order asked, each with its
    /// question's kind (the section's part byte).
    Ask(Vec<(QuestionKind, Result<Answer, EngineError>)>),
    /// What the transaction changed, or why it was refused.
    Apply(Result<Changes, EngineError>),
    /// What the undo changed.
    Undo(Result<Changed, EngineError>),
    /// What the redo changed.
    Redo(Result<Changed, EngineError>),
    /// What the opened file was: its version and what was left out.
    Open(Result<OpenInfo, EngineError>),
    /// The file's bytes and how many parts were left out (R199).
    Save(Result<Saved, EngineError>),
    /// Whether the budget was set.
    SetBudget(Result<(), EngineError>),
    /// Whether the access was set.
    SetAccess(Result<(), EngineError>),
    /// What the recalculation changed.
    RecalcVolatile(Result<Changed, EngineError>),
    /// What the slice changed.
    Continue(Result<Changed, EngineError>),
    /// What the run changed.
    KeepGoing(Result<Changed, EngineError>),
    /// What stopping changed.
    Stop(Result<Changed, EngineError>),
    /// A message whose header or kind doesn't read.
    Unreadable(EngineError),
}

impl Reply {
    /// The same answer, failed with `error`: for one too big to write.
    pub fn failed(&self, error: EngineError) -> Reply {
        match self {
            Reply::Ask(answers) => Reply::Ask(answers.iter().map(|(kind, _)| (*kind, Err(error))).collect()),
            Reply::Apply(_) => Reply::Apply(Err(error)),
            Reply::Undo(_) => Reply::Undo(Err(error)),
            Reply::Redo(_) => Reply::Redo(Err(error)),
            Reply::Open(_) => Reply::Open(Err(error)),
            Reply::Save(_) => Reply::Save(Err(error)),
            Reply::SetBudget(_) => Reply::SetBudget(Err(error)),
            Reply::SetAccess(_) => Reply::SetAccess(Err(error)),
            Reply::RecalcVolatile(_) => Reply::RecalcVolatile(Err(error)),
            Reply::Continue(_) => Reply::Continue(Err(error)),
            Reply::KeepGoing(_) => Reply::KeepGoing(Err(error)),
            Reply::Stop(_) => Reply::Stop(Err(error)),
            Reply::Unreadable(_) => Reply::Unreadable(error),
        }
    }

    /// The kind in the answer's header (R110).
    pub const fn kind(&self) -> u16 {
        let request = match self {
            Reply::Ask(_) => MessageKind::Ask,
            Reply::Apply(_) => MessageKind::Apply,
            Reply::Undo(_) => MessageKind::Undo,
            Reply::Redo(_) => MessageKind::Redo,
            Reply::Open(_) => MessageKind::Open,
            Reply::Save(_) => MessageKind::Save,
            Reply::SetBudget(_) => MessageKind::SetBudget,
            Reply::SetAccess(_) => MessageKind::SetAccess,
            Reply::RecalcVolatile(_) => MessageKind::RecalcVolatile,
            Reply::Continue(_) => MessageKind::Continue,
            Reply::KeepGoing(_) => MessageKind::KeepGoing,
            Reply::Stop(_) => MessageKind::Stop,
            Reply::Unreadable(_) => return UNREADABLE,
        };
        ANSWER | request.number()
    }
}

/// The status of a change: `timeout` when the run paused before it was
/// done (R186), `held` when the guard holds a formula (R187); the change
/// itself is made either way and its answer follows.
fn change_status(changed: &Changed) -> Result<(), EngineError> {
    match (changed.done, &changed.held) {
        (true, _) => Ok(()),
        (false, None) => Err(EngineError::Timeout),
        (false, Some(_)) => Err(EngineError::Held),
    }
}

/// The status, the changed list and, when held, the formula held and the
/// milliseconds it ran (R187).
fn write_status_and_changed(w: &mut ByteWriter, changed: &Changed, keys: &Keys) {
    write_status(w, change_status(changed));
    write_changed(w, changed, keys);
    if let (false, Some((at, millis))) = (changed.done, &changed.held) {
        write_some_address(w, at, keys);
        w.f64(*millis);
    }
}

fn write_changed_answer(w: &mut ByteWriter, answer: &Result<Changed, EngineError>, keys: &Keys) {
    match answer {
        Ok(changed) => write_status_and_changed(w, changed, keys),
        Err(error) => write_status(w, Err(*error)),
    }
}

/// An answer's bytes (R110).
pub fn write_reply(reply: &Reply, id: u32, keys: &Keys) -> Result<Vec<u8>, EngineError> {
    let mut w = ByteWriter::new();
    match reply {
        Reply::Ask(answers) => {
            for (question, answer) in answers {
                w.section(question.number(), |w| match answer {
                    Ok(told) => {
                        let mark = w.mark();
                        write_status(w, Ok(()));
                        if let Err(error) = write_answer(w, told, keys) {
                            // A value the wire can't carry: the section
                            // answers why, and nothing else (R111).
                            w.truncate(mark);
                            write_status(w, Err(error));
                        }
                    }
                    Err(error) => write_status(w, Err(*error)),
                });
            }
        }
        Reply::Apply(answer) => w.section(0, |w| match answer {
            Ok(changes) => {
                write_status_and_changed(w, &changes.changed, keys);
                w.count(changes.record.len());
                w.bytes(&changes.record);
                write_made(w, &changes.made);
            }
            Err(error) => write_status(w, Err(*error)),
        }),
        Reply::Undo(answer)
        | Reply::Redo(answer)
        | Reply::RecalcVolatile(answer)
        | Reply::Continue(answer)
        | Reply::KeepGoing(answer)
        | Reply::Stop(answer) => {
            w.section(0, |w| write_changed_answer(w, answer, keys));
        }
        Reply::SetBudget(answer) | Reply::SetAccess(answer) => w.section(0, |w| write_status(w, *answer)),
        Reply::Open(answer) => w.section(0, |w| match answer {
            Ok(info) => {
                write_status(w, Ok(()));
                w.u16(info.major);
                w.u16(info.minor);
                w.u8(info.results);
                w.u32(info.kept);
                w.u32(info.at_risk);
            }
            Err(error) => write_status(w, Err(*error)),
        }),
        Reply::Save(answer) => w.section(0, |w| match answer {
            Ok(saved) => {
                write_status(w, Ok(()));
                w.count(saved.bytes.len());
                w.bytes(&saved.bytes);
                w.u32(saved.left_out);
            }
            Err(error) => write_status(w, Err(*error)),
        }),
        Reply::Unreadable(error) => w.section(0, |w| write_status(w, Err(*error))),
    }
    w.finish(reply.kind(), id)
}

/// Reads a changed answer: `ok`, `timeout` and `held` carry the list
/// (R186, R187).
fn read_changed_answer(
    r: &mut ByteReader<'_>,
    keys: &mut KeyTable<'_>,
) -> Result<Result<Changed, EngineError>, EngineError> {
    let status = read_status(r)?;
    read_changed_after(r, keys, status)
}

/// The changed list after its status, with the held formula when `held`.
fn read_changed_after(
    r: &mut ByteReader<'_>,
    keys: &mut KeyTable<'_>,
    status: Result<(), EngineError>,
) -> Result<Result<Changed, EngineError>, EngineError> {
    match status {
        Ok(()) => Ok(Ok(read_changed(r, keys, true)?)),
        Err(EngineError::Timeout) => Ok(Ok(read_changed(r, keys, false)?)),
        Err(EngineError::Held) => {
            let mut changed = read_changed(r, keys, false)?;
            let at = read_some_address(r, keys)?;
            changed.held = Some((at, r.f64()?));
            Ok(Ok(changed))
        }
        Err(error) => Ok(Err(error)),
    }
}

/// An answer read from bytes, with its request's id (`None` when it
/// doesn't read).
pub fn read_reply(bytes: &[u8], keys: &mut Keys) -> Result<(u32, Reply), EngineError> {
    let mut table = KeyTable::Grow(keys);
    let keys = &mut table;
    let (header, mut body) = ByteReader::open(bytes)?;
    if header.kind == UNREADABLE {
        let (_, mut section) = body.section()?.ok_or_else(malformed)?;
        let error = read_status(&mut section)?.err().ok_or_else(malformed)?;
        section.done()?;
        return Ok((header.request, Reply::Unreadable(error)));
    }
    if header.kind & ANSWER == 0 {
        return Err(malformed());
    }
    let kind = MessageKind::from_number(header.kind & !ANSWER).ok_or_else(malformed)?;
    let reply = if kind == MessageKind::Ask {
        let mut answers = Vec::new();
        while let Some((part, mut section)) = body.section()? {
            let question = QuestionKind::from_number(part).ok_or_else(malformed)?;
            let answer = match read_status(&mut section)? {
                Ok(()) => Ok(read_answer(&mut section, question, keys)?),
                Err(error) => Err(error),
            };
            section.done()?;
            answers.push((question, answer));
        }
        Reply::Ask(answers)
    } else {
        let (_, mut r) = body.section()?.ok_or_else(malformed)?;
        let reply = match kind {
            MessageKind::Apply => {
                let status = read_status(&mut r)?;
                Reply::Apply(match read_changed_after(&mut r, keys, status)? {
                    Ok(changed) => {
                        let count = r.count(1)?;
                        let record = r.bytes(count)?.to_vec();
                        Ok(Changes {
                            changed,
                            record,
                            made: read_made(&mut r)?,
                        })
                    }
                    Err(error) => Err(error),
                })
            }
            MessageKind::Undo => Reply::Undo(read_changed_answer(&mut r, keys)?),
            MessageKind::Redo => Reply::Redo(read_changed_answer(&mut r, keys)?),
            MessageKind::RecalcVolatile => Reply::RecalcVolatile(read_changed_answer(&mut r, keys)?),
            MessageKind::Continue => Reply::Continue(read_changed_answer(&mut r, keys)?),
            MessageKind::KeepGoing => Reply::KeepGoing(read_changed_answer(&mut r, keys)?),
            MessageKind::Stop => Reply::Stop(read_changed_answer(&mut r, keys)?),
            MessageKind::Open => Reply::Open(match read_status(&mut r)? {
                Ok(()) => Ok(OpenInfo {
                    major: r.u16()?,
                    minor: r.u16()?,
                    results: r.u8()?,
                    kept: r.u32()?,
                    at_risk: r.u32()?,
                }),
                Err(error) => Err(error),
            }),
            MessageKind::SetBudget => Reply::SetBudget(read_status(&mut r)?),
            MessageKind::SetAccess => Reply::SetAccess(read_status(&mut r)?),
            MessageKind::Save => Reply::Save(match read_status(&mut r)? {
                Ok(()) => {
                    let count = r.count(1)?;
                    let bytes = r.bytes(count)?.to_vec();
                    Ok(Saved {
                        bytes,
                        left_out: r.u32()?,
                    })
                }
                Err(error) => Err(error),
            }),
            MessageKind::Ask => unreachable!("handled above"),
        };
        r.done()?;
        if body.section()?.is_some() {
            return Err(malformed());
        }
        reply
    };
    Ok((header.request, reply))
}
