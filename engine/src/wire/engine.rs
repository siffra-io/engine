//! R112: the engine as the page talks to it. `Engine::answer` takes one
//! request's bytes and gives back one answer's bytes, with the same request
//! id. Nothing is ever sent unasked (no pushes).

use crate::calc::Budget;
use crate::document::Document;
use crate::error::EngineError;
use crate::file::KeptFile;
use crate::functions::Functions;
use crate::wire::answer::Answer;
use crate::wire::bytes::request_of;
use crate::wire::codes::MessageKind;
use crate::wire::reply::{Changes, Reply, write_reply};
use crate::wire::request::{Asked, Request, asked_kind, read_request};
use crate::wire::seal::seal;
use crate::wire::unseal::unseal;

/// The longest answer: the page reads its length as 4 bytes (R110).
pub(crate) const MAX_ANSWER: usize = u32::MAX as usize;

/// One document behind the language (R112), with the functions its
/// formulas call and the app's clock for the time budget (R90).
#[derive(Debug)]
pub struct Engine {
    doc: Document,
    functions: Functions,
    clock: fn() -> f64,
    /// R238: the host's formatter, when it gave one.
    formatter: Option<crate::format_host::Formatter>,
    /// What is kept of the file the document came from (R197).
    file: KeptFile,
}

impl Engine {
    /// An engine with an empty document, the given functions and the app's clock, which times the recalculation budget (R90).
    pub fn new(functions: Functions, clock: fn() -> f64) -> Engine {
        Engine::with(Document::new(), functions, clock)
    }

    /// The app's clock also times the guard (R187).
    fn with(mut doc: Document, functions: Functions, clock: fn() -> f64) -> Engine {
        doc.calc.clock = Some(clock);
        Engine {
            doc,
            functions,
            clock,
            formatter: None,
            file: KeptFile::default(),
        }
    }

    /// R238: the same engine, asking this formatter for the text of a value
    /// in a format (TEXT, FIXED). An engine made without one answers those
    /// functions as not available.
    #[must_use]
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    pub(crate) fn formatting(mut self, formatter: crate::format_host::Formatter) -> Engine {
        self.formatter = Some(formatter);
        self.doc.calc.formatter = Some(formatter);
        self
    }

    /// An engine over a document the benchmarks built (`bench` feature).
    #[cfg(feature = "bench")]
    pub fn over_for_bench(doc: Document, functions: Functions, clock: fn() -> f64) -> Engine {
        Engine::with(doc, functions, clock)
    }

    /// An engine over a document built some other way, for tests.
    #[cfg(test)]
    pub(crate) fn over(doc: Document, functions: Functions, clock: fn() -> f64) -> Engine {
        Engine::with(doc, functions, clock)
    }

    #[cfg(test)]
    pub(crate) fn document_mut(&mut self) -> &mut Document {
        &mut self.doc
    }

    /// The document, for reading in tests and benchmarks.
    pub fn document(&self) -> &Document {
        &self.doc
    }

    /// Answers one message (R112). A message that doesn't read answers
    /// `unspecified` under the unreadable kind, with its request id if
    /// the header reads, and 0 if not.
    pub fn answer(&mut self, message: &[u8]) -> Vec<u8> {
        // Only an `apply` that is carried out gives keys their ids: a refused
        // or unreadable one leaves the key table as it was (gate 7).
        let applying = crate::wire::bytes::kind_of(message) == Some(MessageKind::Apply.number());
        let kept = applying.then(|| self.doc.keys.clone());
        let (id, reply) = match read_request(message, &mut self.doc.keys) {
            Ok((id, request)) => (id, self.reply(request)),
            Err(error) => (request_of(message), Reply::Unreadable(error)),
        };
        if let Some(kept) = kept
            && !matches!(reply, Reply::Apply(Ok(_)))
        {
            self.doc.keys = kept;
        }
        self.written(&reply, id, MAX_ANSWER)
    }

    /// The answer's bytes, at most `max` long. One too big for its 4-byte
    /// counts, or longer than `max`, answers the error instead: the entry
    /// hands the page the answer's length in 4 bytes, so it never clamps.
    pub(crate) fn written(&self, reply: &Reply, id: u32, max: usize) -> Vec<u8> {
        let refused = |error| write_reply(&reply.failed(error), id, &self.doc.keys).unwrap_or_default();
        match write_reply(reply, id, &self.doc.keys) {
            Ok(bytes) if bytes.len() <= max => bytes,
            Ok(_) => refused(EngineError::OutOfRange),
            Err(error) => refused(error),
        }
    }

    /// Answers one typed request.
    pub fn reply(&mut self, request: Request) -> Reply {
        let (request, context) = match request {
            Request::WithContext { context, request } if request.recalculates() => (*request, Some(context)),
            Request::WithContext { .. } => return Reply::Unreadable(crate::wire::bytes::malformed()),
            request => (request, None),
        };
        let recalculates = request.recalculates();
        if recalculates && let Err(error) = self.doc.set_recalc_context(context) {
            return Reply::Unreadable(error);
        }
        let functions = &self.functions;
        let doc = &mut self.doc;
        let reply = match request {
            Request::WithContext { .. } => unreachable!("unwrapped above"),
            Request::Ask(questions) => Reply::Ask(
                questions
                    .into_iter()
                    .map(|asked| {
                        let kind = asked_kind(&asked);
                        let told = match asked {
                            Asked::Outline => doc.outline(functions).map(Answer::Outline),
                            Asked::Window(window) => doc.window(&window).map(Answer::Window),
                            Asked::CellInfo(at) => doc.cell_info(&at, functions).map(Answer::CellInfo),
                            Asked::Resolve { text, at } => Ok(Answer::Resolve(doc.resolve_text(&text, &at, functions))),
                            Asked::Evaluate { text, at, overrides } => doc
                                .evaluate_text(&text, &at, &overrides, functions)
                                .map(Answer::Evaluate),
                            Asked::Find(ask) => doc.find_text(&ask, functions).map(Answer::Find),
                            Asked::Uses(id) => doc.validation_uses(id).map(Answer::Uses),
                            Asked::NamedStyleUses(id) => doc
                                .named_style_uses(id)
                                .map(|(slots, lines)| Answer::NamedStyleUses { slots, lines }),
                        };
                        (kind, told)
                    })
                    .collect(),
            ),
            Request::Apply(transaction) => Reply::Apply(doc.apply(transaction, functions).map(|applied| Changes {
                changed: applied.changed,
                record: seal(&applied.record),
                made: applied.made,
            })),
            Request::Undo(bytes) => Reply::Undo(unseal(&bytes, doc).and_then(|record| doc.undo(&record, functions))),
            Request::Redo(bytes) => Reply::Redo(unseal(&bytes, doc).and_then(|record| doc.redo(&record, functions))),
            Request::Open(bytes) => {
                // A refused open changes nothing (R199).
                let (mut opened, file, info) = match crate::file::open(&bytes, functions) {
                    Ok(opened) => opened,
                    Err(error) => return Reply::Open(Err(error)),
                };
                opened.calc.clock = Some(self.clock);
                opened.calc.formatter = self.formatter;
                opened.calc.budget = doc.calc.budget;
                self.doc = opened;
                self.file = file;
                return Reply::Open(Ok(info));
            }
            Request::Save(results) => {
                // Shifts waiting on a Grid are written in first, so every
                // formula is saved where it is now (R196).
                doc.settle_busy(true);
                return Reply::Save(Ok(crate::file::save(doc, functions, results, &self.file)));
            }
            Request::SetBudget(millis) => {
                let clock = self.clock;
                doc.set_budget(millis.map(|millis| Budget { millis, clock }));
                Reply::SetBudget(Ok(()))
            }
            Request::SetAccess(access) => {
                doc.set_access(access);
                Reply::SetAccess(Ok(()))
            }
            Request::RecalcVolatile => {
                let spills = doc.calc.spills.clone();
                let recalculated = doc.recalc_volatile(functions);
                Reply::RecalcVolatile(Ok(doc.changed_list(&[], &recalculated, &spills)))
            }
            Request::Continue => {
                let spills = doc.calc.spills.clone();
                let recalculated = doc.continue_run(functions);
                Reply::Continue(Ok(doc.changed_list(&[], &recalculated, &spills)))
            }
            Request::KeepGoing => {
                let spills = doc.calc.spills.clone();
                let recalculated = doc.keep_going(functions);
                Reply::KeepGoing(Ok(doc.changed_list(&[], &recalculated, &spills)))
            }
            Request::Stop => {
                let spills = doc.calc.spills.clone();
                let recalculated = doc.stop_held(functions);
                Reply::Stop(Ok(doc.changed_list(&[], &recalculated, &spills)))
            }
        };
        // A context belongs to this request. In particular, an opaque undo
        // record refused before replay must not leave an event queued behind it.
        if recalculates {
            doc.calc.next_context = None;
        }
        // R197: any change to the document means a save writes it afresh.
        if matches!(reply, Reply::Apply(Ok(_)) | Reply::Undo(Ok(_)) | Reply::Redo(Ok(_))) {
            self.file.edited = true;
        }
        reply
    }
}
