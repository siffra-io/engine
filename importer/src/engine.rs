//! Builds the document inside the engine, through the engine's language only
//! (R112), as the app would: the importer never reaches into the engine.

use siffra_engine::Engine;

use crate::wire::{self, Cells, Op, Refused};

/// A new engine over an empty document, with every function shape the app
/// has (R59a), as the browser makes it (`entry::engine_new`).
pub fn new_engine() -> Engine {
    let raw = siffra_engine::entry::engine_new();
    // SAFETY: `engine_new` hands over a box it made, once.
    *unsafe { Box::from_raw(raw) }
}

/// One engine and its request counter.
pub struct Session {
    engine: Engine,
    request: u32,
    /// Sent with every transaction, so NOW, TODAY and RAND can calculate.
    pub context: Option<wire::Context>,
}

/// The largest window the engine answers, in cells (`MAX_WINDOW`).
const MAX_WINDOW: u64 = 1 << 20;

/// How many operations go in one transaction before a refusal is looked for
/// by halves.
const CHUNK: usize = 4096;

impl Default for Session {
    fn default() -> Session {
        Session::new()
    }
}

impl Session {
    pub fn new() -> Session {
        Session {
            engine: new_engine(),
            request: 0,
            context: None,
        }
    }

    fn next(&mut self) -> u32 {
        self.request += 1;
        self.request
    }

    /// One transaction (R100): the ids it made, or why it was refused.
    pub fn apply(&mut self, ops: &[Op]) -> Result<Vec<u64>, Refused> {
        let id = self.next();
        let answer = self.engine.answer(&wire::apply(ops, self.context, id));
        wire::applied(&answer)
    }

    /// Applies operations that don't depend on each other, in chunks. A
    /// refused chunk is split in halves until each refused operation stands
    /// alone; those are answered with their refusal, by index, and the rest
    /// are applied.
    pub fn apply_each(&mut self, ops: &[Op]) -> Vec<(usize, Refused)> {
        let mut refused = Vec::new();
        let mut start = 0;
        while start < ops.len() {
            let end = (start + CHUNK).min(ops.len());
            self.apply_halves(ops, start, end, &mut refused);
            start = end;
        }
        refused
    }

    fn apply_halves(
        &mut self,
        ops: &[Op],
        start: usize,
        end: usize,
        refused: &mut Vec<(usize, Refused)>,
    ) {
        if start == end {
            return;
        }
        match self.apply(&ops[start..end]) {
            Ok(_) => {}
            Err(why) if end - start == 1 => refused.push((start, why)),
            Err(_) => {
                let middle = start + (end - start) / 2;
                self.apply_halves(ops, start, middle, refused);
                self.apply_halves(ops, middle, end, refused);
            }
        }
    }

    /// Every filled cell of a block's Grid in the rectangle, counted from 0,
    /// read in windows the engine takes, and why each error that says so
    /// went wrong (R141).
    pub fn cells(
        &mut self,
        block: u64,
        rows: u32,
        columns: u32,
    ) -> Result<(Cells, Vec<wire::Why>), Refused> {
        let mut out = Vec::new();
        let mut whys = Vec::new();
        if rows == 0 || columns == 0 {
            return Ok((out, whys));
        }
        let step = (MAX_WINDOW / u64::from(columns)).clamp(1, 1 << 16) as u32;
        let mut row = 0;
        while row < rows {
            let last = (row + step - 1).min(rows - 1);
            let id = self.next();
            let answer = self.engine.answer(&wire::windows(
                &[(block, (row, last), (0, columns - 1))],
                id,
            ));
            let mut answers = wire::windows_answer(&answer, &[columns])?;
            let (cells, reasons) = answers.pop().ok_or(Refused::Bytes)??;
            out.extend(cells.into_iter().map(|(r, c, v)| (r + row, c, v)));
            whys.extend(reasons.into_iter().map(|w| wire::Why {
                row: w.row + row,
                ..w
            }));
            row = last + 1;
        }
        Ok((out, whys))
    }

    /// Opens a `.grid` file in place of the document (R197).
    pub fn open(&mut self, file: &[u8]) -> Result<(), Refused> {
        let id = self.next();
        let answer = self.engine.answer(&wire::open(file, id));
        wire::opened(&answer)
    }

    /// The workbook as a `.grid` file, with results or without (R198).
    pub fn save(&mut self, results: bool) -> Result<Vec<u8>, Refused> {
        let id = self.next();
        let answer = self.engine.answer(&wire::save(results, id));
        wire::saved(&answer)
    }
}
