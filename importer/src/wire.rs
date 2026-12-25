//! The engine's language (R110–R113), the part the importer speaks.
//!
//! The importer is outside the engine (P5), so it talks to it the way the
//! app does: requests as bytes, answers as bytes. This writes the few
//! requests it sends (add blocks and sheets, set values and formulas, ask
//! windows, save) and reads the answers it needs. The byte layout is the
//! engine's (`engine/src/wire/`); the tests here check it against the
//! engine's own reader and printer.

use std::collections::HashMap;

use siffra_engine::CommandKind;
use siffra_engine::ErrorKind;
use siffra_engine::wire::codes::{error_byte, kind, made, operation_byte, step};

const MARK: [u8; 3] = *b"GE2";
const VERSION: u8 = 1;
const HEADER: usize = 16;

/// The request kinds (R112).
pub const ASK: u16 = 1;
pub const APPLY: u16 = 2;
pub const OPEN: u16 = 5;
pub const SAVE: u16 = 6;

/// The window question's part byte (R112).
const WINDOW: u8 = 2;

const fn line(at: usize) -> usize {
    (at + 7) & !7
}

/// One request being written: the body, and each piece of text once.
#[derive(Default)]
pub struct Writer {
    body: Vec<u8>,
    words: Vec<u8>,
    ends: Vec<u32>,
    seen: HashMap<String, u32>,
}

impl Writer {
    pub fn u8(&mut self, v: u8) {
        self.body.push(v);
    }
    pub fn u32(&mut self, v: u32) {
        self.body.extend(v.to_le_bytes());
    }
    pub fn u64(&mut self, v: u64) {
        self.body.extend(v.to_le_bytes());
    }
    pub fn i32(&mut self, v: i32) {
        self.body.extend(v.to_le_bytes());
    }
    pub fn f64(&mut self, v: f64) {
        self.body.extend(v.to_le_bytes());
    }
    pub fn count(&mut self, n: usize) {
        self.u32(u32::try_from(n).unwrap_or(u32::MAX));
    }
    pub fn text(&mut self, text: &str) {
        let number = match self.seen.get(text) {
            Some(&n) => n,
            None => {
                let n = self.ends.len() as u32;
                self.words.extend_from_slice(text.as_bytes());
                self.ends.push(self.words.len() as u32);
                self.seen.insert(text.to_string(), n);
                n
            }
        };
        self.u32(number);
    }
    fn align(&mut self) {
        self.body.resize(line(self.body.len()), 0);
    }
    /// One section: its length, its part byte, the content, then padding.
    pub fn section(&mut self, part: u8, content: impl FnOnce(&mut Writer)) {
        self.align();
        let frame = self.body.len();
        self.u32(0);
        self.body.extend([part, 0, 0, 0]);
        let start = self.body.len();
        content(self);
        let length = (self.body.len() - start) as u32;
        self.body[frame..frame + 4].copy_from_slice(&length.to_le_bytes());
        self.align();
    }
    /// The whole message: header, text table, body.
    pub fn finish(mut self, kind: u16, request: u32) -> Vec<u8> {
        self.align();
        let mut table = Vec::with_capacity(8 + 4 * self.ends.len() + self.words.len());
        table.extend((self.ends.len() as u32).to_le_bytes());
        table.extend(0u32.to_le_bytes());
        for end in &self.ends {
            table.extend(end.to_le_bytes());
        }
        table.extend_from_slice(&self.words);
        table.resize(line(table.len()), 0);
        let length = (table.len() + self.body.len()) as u32;
        let mut message = Vec::with_capacity(HEADER + length as usize);
        message.extend_from_slice(&MARK);
        message.push(VERSION);
        message.extend(kind.to_le_bytes());
        message.extend(0u16.to_le_bytes());
        message.extend(request.to_le_bytes());
        message.extend(length.to_le_bytes());
        message.extend_from_slice(&table);
        message.extend_from_slice(&self.body);
        message
    }
}

/// A block id, or "new #k": the block operation `k` of the same transaction
/// adds (R108).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Block {
    Id(u64),
    New(usize),
}

impl Block {
    fn wire(self) -> u64 {
        match self {
            Block::Id(id) => id,
            Block::New(k) => (1 << 63) | k as u64,
        }
    }
}

/// A value the importer writes (R111).
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Number(f64),
    Text(String),
    Boolean(bool),
    /// Days since 1970-01-01.
    Date(i32),
    /// Milliseconds since midnight.
    Time(u32),
    /// Milliseconds since 1970, no time zone.
    DateTime(f64),
    /// Milliseconds.
    Duration(f64),
    Error(ErrorKind),
    Object(Vec<(String, Value)>),
    List(Vec<Value>),
    /// A formula's text, starting with `=`: only inside an Object or List,
    /// as one of its slots (a validation's limit).
    Formula(String),
}

/// An operation the importer sends (SPEC.md, "Commands").
#[derive(Clone, Debug)]
pub enum Op {
    AddBlock,
    RenameBlock {
        block: Block,
        name: String,
    },
    /// Sets `_layout` (R15).
    MoveBlock {
        block: Block,
        layout: Value,
    },
    /// The block's `data` becomes an empty Grid (R111).
    MakeGrid {
        block: Block,
    },
    /// Sets a property of the block to a value (R111).
    SetProperty {
        block: Block,
        key: String,
        value: Value,
    },
    AddSheet {
        name: String,
    },
    SetValue {
        block: Block,
        row: u32,
        column: u32,
        value: Value,
    },
    SetFormula {
        block: Block,
        row: u32,
        column: u32,
        text: String,
    },
    /// A workbook Name holding a formula (R50).
    AddName {
        name: String,
        formula: String,
    },
    /// A look for the style dictionary (R60): font, fill, border, alignment
    /// and protection parts, and a number format code. The answer lists its
    /// style id.
    AddStyle {
        parts: [Option<Vec<(String, Value)>>; 5],
        format: Option<String>,
    },
    /// A cell's look, by style id (R60).
    SetStyle {
        block: Block,
        row: u32,
        column: u32,
        style: u32,
    },
    /// A validation object (R65). The answer lists its id.
    AddValidation {
        object: Vec<(String, Value)>,
    },
    /// A cell's validation, by id (R65).
    SetValidation {
        block: Block,
        row: u32,
        column: u32,
        validation: u32,
    },
    /// A comment with its first message (R67).
    AddComment {
        block: Block,
        row: u32,
        column: u32,
        message: Vec<(String, Value)>,
    },
}

fn object(w: &mut Writer, entries: &[(String, Value)]) {
    w.count(entries.len());
    for (key, v) in entries {
        w.text(key);
        value(w, v);
    }
}

fn cell_address(w: &mut Writer, block: Block, cell: Option<(u32, u32)>) {
    property_address(w, block, "data", cell);
}

/// A property's address, or a cell's in the Grid it holds.
fn property_address(w: &mut Writer, block: Block, key: &str, cell: Option<(u32, u32)>) {
    w.u8(step::BLOCK);
    w.u64(block.wire());
    w.count(if cell.is_some() { 2 } else { 1 });
    w.u8(step::KEY);
    w.text(key);
    if let Some((row, column)) = cell {
        w.u8(step::CELL);
        w.u32(row + 1);
        w.u32(column + 1);
    }
    // No range end.
    w.u8(0);
}

fn value(w: &mut Writer, v: &Value) {
    match v {
        Value::Number(n) => {
            w.u8(kind::NUMBER);
            w.f64(*n);
        }
        Value::Text(t) => {
            w.u8(kind::TEXT);
            w.text(t);
        }
        Value::Boolean(b) => {
            w.u8(kind::BOOLEAN);
            w.u8(u8::from(*b));
        }
        Value::Date(d) => {
            w.u8(kind::DATE);
            w.i32(*d);
        }
        Value::Time(ms) => {
            w.u8(kind::TIME);
            w.u32(*ms);
        }
        Value::DateTime(ms) => {
            w.u8(kind::DATETIME);
            w.f64(*ms);
        }
        Value::Duration(ms) => {
            w.u8(kind::DURATION);
            w.f64(*ms);
        }
        Value::Error(e) => {
            w.u8(kind::ERROR);
            w.u8(error_byte(*e));
            // No origin, no reason.
            w.u8(step::NO_ROOT);
            w.u8(0);
        }
        Value::Formula(text) => {
            w.u8(kind::FORMULA);
            w.text(text);
        }
        Value::Object(entries) => {
            w.u8(kind::OBJECT);
            w.count(entries.len());
            for (key, v) in entries {
                w.text(key);
                value(w, v);
            }
        }
        Value::List(items) => {
            w.u8(kind::LIST);
            w.count(items.len());
            for v in items {
                value(w, v);
            }
        }
    }
}

fn op(w: &mut Writer, o: &Op) {
    let byte = |k| operation_byte(k);
    match o {
        Op::AddBlock => w.u8(byte(CommandKind::AddBlock)),
        Op::RenameBlock { block, name } => {
            w.u8(byte(CommandKind::RenameBlock));
            w.u64(block.wire());
            w.text(name);
        }
        Op::MoveBlock { block, layout } => {
            w.u8(byte(CommandKind::MoveBlock));
            w.u64(block.wire());
            value(w, layout);
        }
        Op::MakeGrid { block } => {
            w.u8(byte(CommandKind::SetProperty));
            cell_address(w, *block, None);
            w.u8(kind::EMPTY_GRID);
            // No style, no validation.
            w.u32(0);
            w.u32(0);
        }
        Op::SetProperty {
            block,
            key,
            value: v,
        } => {
            w.u8(byte(CommandKind::SetProperty));
            property_address(w, *block, key, None);
            value(w, v);
            // No style, no validation.
            w.u32(0);
            w.u32(0);
        }
        Op::AddSheet { name } => {
            w.u8(byte(CommandKind::AddSheet));
            w.text(name);
        }
        Op::SetValue {
            block,
            row,
            column,
            value: v,
        } => {
            w.u8(byte(CommandKind::SetValue));
            cell_address(w, *block, Some((*row, *column)));
            value(w, v);
        }
        Op::SetFormula {
            block,
            row,
            column,
            text,
        } => {
            w.u8(byte(CommandKind::SetFormula));
            cell_address(w, *block, Some((*row, *column)));
            w.text(text);
        }
        Op::AddStyle { parts, format } => {
            w.u8(byte(CommandKind::AddStyle));
            for part in parts {
                w.u8(u8::from(part.is_some()));
                if let Some(entries) = part {
                    object(w, entries);
                }
            }
            w.u8(u8::from(format.is_some()));
            if let Some(code) = format {
                w.text(code);
            }
            // R226: based on no named style.
            w.u32(0);
        }
        Op::SetStyle {
            block,
            row,
            column,
            style,
        } => {
            w.u8(byte(CommandKind::SetStyle));
            cell_address(w, *block, Some((*row, *column)));
            w.u32(*style);
        }
        Op::AddValidation { object: entries } => {
            w.u8(byte(CommandKind::AddValidation));
            object(w, entries);
        }
        Op::SetValidation {
            block,
            row,
            column,
            validation,
        } => {
            w.u8(byte(CommandKind::SetValidation));
            cell_address(w, *block, Some((*row, *column)));
            w.u32(*validation);
        }
        Op::AddComment {
            block,
            row,
            column,
            message,
        } => {
            w.u8(byte(CommandKind::AddComment));
            cell_address(w, *block, Some((*row, *column)));
            object(w, message);
        }
        Op::AddName { name, formula } => {
            w.u8(byte(CommandKind::AddName));
            w.text(name);
            // A value of its own: a formula slot, no style, no validation.
            w.u8(0);
            w.u8(kind::FORMULA);
            w.text(formula);
            w.u32(0);
            w.u32(0);
        }
    }
}

/// An `apply` request: one transaction (R100).
pub fn apply(ops: &[Op], context: Option<Context>, request: u32) -> Vec<u8> {
    let mut w = Writer::default();
    w.section(0, |w| {
        w.count(ops.len());
        for o in ops {
            op(w, o);
        }
    });
    if let Some(c) = context {
        w.section(1, |w| {
            w.f64(c.utc_millis);
            w.i32(c.offset_minutes);
            w.u64(c.seed);
        });
    }
    w.finish(APPLY, request)
}

/// What a calculation may ask the app (R207): the time for NOW and TODAY,
/// and the seed for RAND.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Context {
    /// Whole milliseconds since 1970, UTC.
    pub utc_millis: f64,
    /// Minutes east of UTC.
    pub offset_minutes: i32,
    pub seed: u64,
}

/// A window to ask for: block, first and last row, first and last column.
pub type WindowAsk = (u64, (u32, u32), (u32, u32));

/// An `ask` with one window per entry: block, first and last row, first and
/// last column, counted from 0. Kinds and values only.
pub fn windows(asks: &[WindowAsk], request: u32) -> Vec<u8> {
    let mut w = Writer::default();
    for &(block, rows, columns) in asks {
        w.section(WINDOW, |w| {
            w.u64(block);
            for n in [rows.0, rows.1, columns.0, columns.1] {
                w.u32(n + 1);
            }
            w.u8(0);
        });
    }
    w.finish(ASK, request)
}

/// A `save` request, with results or without (R198).
pub fn save(results: bool, request: u32) -> Vec<u8> {
    let mut w = Writer::default();
    w.section(0, |w| w.u8(u8::from(results)));
    w.finish(SAVE, request)
}

/// An `open` request: a `.grid` file's bytes (R197).
pub fn open(file: &[u8], request: u32) -> Vec<u8> {
    let mut w = Writer::default();
    w.section(0, |w| {
        w.count(file.len());
        w.body.extend_from_slice(file);
    });
    w.finish(OPEN, request)
}

/// Whether an `open` worked.
pub fn opened(answer: &[u8]) -> Read<()> {
    let mut r = Reader::open(answer)?;
    let (_, mut s) = r.section()?.ok_or(Refused::Bytes)?;
    s.status()
}

/// An answer that didn't read, or the engine's refusal: its status byte.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// The answer's bytes don't read.
    Bytes,
    /// The engine error kind's status byte (R110).
    Status(u8),
}

impl Refused {
    /// The engine's name for the refusal (R89).
    pub fn name(self) -> &'static str {
        match self {
            Refused::Bytes => "unreadable answer",
            Refused::Status(byte) => siffra_engine::wire::codes::status_of(byte)
                .and_then(|s| s.err())
                .map_or("unknown", |k| k.model_name()),
        }
    }
}

/// Reads one answer.
pub struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
    end: usize,
    texts: Vec<&'a str>,
}

type Read<T> = Result<T, Refused>;

impl<'a> Reader<'a> {
    /// The header and text table; the reader then stands at the first section.
    pub fn open(bytes: &'a [u8]) -> Read<Reader<'a>> {
        if bytes.len() < HEADER || bytes[..3] != MARK || bytes[3] != VERSION {
            return Err(Refused::Bytes);
        }
        let mut r = Reader {
            bytes,
            at: HEADER,
            end: bytes.len(),
            texts: Vec::new(),
        };
        let count = r.u32()? as usize;
        let _ = r.u32()?;
        let mut ends = Vec::with_capacity(count);
        for _ in 0..count {
            ends.push(r.u32()? as usize);
        }
        let words_at = r.at;
        let mut start = 0;
        for end in ends {
            let word = bytes
                .get(words_at + start..words_at + end)
                .ok_or(Refused::Bytes)?;
            r.texts
                .push(std::str::from_utf8(word).map_err(|_| Refused::Bytes)?);
            start = end;
        }
        r.at = line(words_at + start);
        Ok(r)
    }
    fn take(&mut self, n: usize) -> Read<&'a [u8]> {
        if self.at + n > self.end {
            return Err(Refused::Bytes);
        }
        let s = &self.bytes[self.at..self.at + n];
        self.at += n;
        Ok(s)
    }
    pub fn u8(&mut self) -> Read<u8> {
        Ok(self.take(1)?[0])
    }
    pub fn u32(&mut self) -> Read<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    pub fn u64(&mut self) -> Read<u64> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }
    pub fn f64(&mut self) -> Read<f64> {
        Ok(f64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }
    pub fn text(&mut self) -> Read<&'a str> {
        let n = self.u32()? as usize;
        self.texts.get(n).copied().ok_or(Refused::Bytes)
    }
    fn align(&mut self) {
        self.at = line(self.at).min(self.end);
    }
    /// The next section's part byte and a reader over its content.
    pub fn section(&mut self) -> Read<Option<(u8, Reader<'a>)>> {
        self.align();
        if self.at >= self.bytes.len() {
            return Ok(None);
        }
        let length = self.u32()? as usize;
        let part = self.take(4)?[0];
        let start = self.at;
        let end = start + length;
        if end > self.bytes.len() {
            return Err(Refused::Bytes);
        }
        self.at = end;
        Ok(Some((
            part,
            Reader {
                bytes: self.bytes,
                at: start,
                end,
                texts: self.texts.clone(),
            },
        )))
    }
    /// The status byte: ok, or the refusal.
    pub fn status(&mut self) -> Read<()> {
        match self.u8()? {
            0 => Ok(()),
            byte => Err(Refused::Status(byte)),
        }
    }
    /// Skips an address in the reference shape (R111).
    fn skip_address(&mut self) -> Read<()> {
        match self.u8()? {
            0 => return Ok(()),
            1 | 2 => {
                self.u64()?;
            }
            _ => return Err(Refused::Bytes),
        }
        let mut last = 0;
        for _ in 0..self.u32()? {
            last = self.u8()?;
            match last {
                1 | 2 => {
                    self.u32()?;
                }
                3..=5 => {
                    self.u32()?;
                    self.u32()?;
                }
                _ => return Err(Refused::Bytes),
            }
        }
        match self.u8()? {
            0 | 3 => {}
            1 | 2 => match last {
                1 => {}
                2 | 5 => {
                    self.u32()?;
                }
                _ => {
                    self.u32()?;
                    self.u32()?;
                }
            },
            4 => {
                self.u8()?;
                self.u32()?;
                self.u32()?;
            }
            _ => return Err(Refused::Bytes),
        }
        Ok(())
    }
}

/// The block ids an `apply` made, in order (R112), or its refusal.
pub fn applied(answer: &[u8]) -> Read<Vec<u64>> {
    let mut r = Reader::open(answer)?;
    let (_, mut s) = r.section()?.ok_or(Refused::Bytes)?;
    s.status()?;
    // The changed list (R107): blocks, cell rectangles, properties, sheets,
    // comments, the workbook's flags.
    for _ in 0..s.u32()? {
        s.u64()?;
    }
    for _ in 0..s.u32()? {
        s.skip_address()?;
        for _ in 0..4 {
            s.u32()?;
        }
    }
    for _ in 0..s.u32()? {
        s.skip_address()?;
    }
    for _ in 0..s.u32()? {
        s.u32()?;
    }
    for _ in 0..s.u32()? {
        s.u32()?;
    }
    // The workbook's flags (R224).
    s.u8()?;
    // The sealed undo record, which the importer has no use for.
    let record = s.u32()? as usize;
    s.take(record)?;
    let mut ids = Vec::new();
    for _ in 0..s.u32()? {
        let what = s.u8()?;
        let id = s.u64()?;
        if what == made::BLOCK
            || what == made::SHEET
            || what == made::STYLE
            || what == made::VALIDATION
        {
            ids.push(id);
        }
    }
    Ok(ids)
}

/// A value as a window draws it (R112).
#[derive(Clone, Debug, PartialEq)]
pub enum Drawn {
    Empty,
    Number(f64),
    Text(String),
    Boolean(bool),
    /// Days since 1970-01-01.
    Date(f64),
    /// Milliseconds since midnight.
    Time(f64),
    /// Milliseconds since 1970.
    DateTime(f64),
    /// Milliseconds.
    Duration(f64),
    Error(ErrorKind),
    /// An Object, List, Array or Table in a cell: its kind byte.
    Container(u8),
}

/// One window's filled cells: (row, column) counted from the window's
/// corner, and the value.
pub type Cells = Vec<(u32, u32, Drawn)>;

/// The answers to a `windows` ask, in order; a refused one is its error.
/// `widths` are the asked windows' widths in columns: a position counts
/// cells in reading order across the window (R112).
/// A window's filled cells and why its errors went wrong.
pub type Window = (Cells, Vec<Why>);

/// Why an error went wrong, as the engine says (R141, R157): the cell, the
/// function that set it and its code.
#[derive(Clone, Debug, PartialEq)]
pub struct Why {
    pub row: u32,
    pub column: u32,
    pub function: Option<String>,
    pub code: String,
}

pub fn windows_answer(answer: &[u8], widths: &[u32]) -> Read<Vec<Read<Window>>> {
    let mut r = Reader::open(answer)?;
    let mut out = Vec::new();
    let mut widths = widths.iter();
    while let Some((_, mut s)) = r.section()? {
        let width = *widths.next().ok_or(Refused::Bytes)?;
        out.push(match s.status() {
            Ok(()) => window(&mut s, width),
            Err(e) => Err(e),
        });
    }
    Ok(out)
}

fn window(r: &mut Reader<'_>, width: u32) -> Read<Window> {
    // The Grid's own size, which the importer knows already.
    let _rows = r.u32()?;
    let _columns = r.u32()?;
    for _ in 0..2 {
        for _ in 0..r.u32()? {
            r.u32()?;
            r.u32()?;
        }
    }
    for _ in 0..r.u32()? {
        r.u32()?;
        r.text()?;
    }
    let n = r.u32()? as usize;
    let _lanes = r.u8()?;
    r.align();
    let mut positions = Vec::with_capacity(n);
    for _ in 0..n {
        positions.push(r.u32()?);
    }
    r.align();
    let kinds = r.take(n)?.to_vec();
    r.align();
    let mut cells = Vec::with_capacity(n);
    for (i, &k) in kinds.iter().enumerate() {
        let raw = r.take(8)?;
        let number = f64::from_le_bytes(raw.try_into().unwrap());
        let drawn = match k {
            kind::EMPTY => Drawn::Empty,
            kind::NUMBER => Drawn::Number(number),
            kind::TEXT => Drawn::Text(
                r.texts
                    .get(number as usize)
                    .copied()
                    .ok_or(Refused::Bytes)?
                    .to_string(),
            ),
            kind::BOOLEAN => Drawn::Boolean(number != 0.0),
            kind::DATE => Drawn::Date(number),
            kind::TIME => Drawn::Time(number),
            kind::DATETIME => Drawn::DateTime(number),
            kind::DURATION => Drawn::Duration(number),
            kind::ERROR => Drawn::Error(
                siffra_engine::wire::codes::error_of(number as u8).ok_or(Refused::Bytes)?,
            ),
            other => Drawn::Container(other),
        };
        let p = positions[i];
        cells.push((p / width.max(1), p % width.max(1), drawn));
    }
    // After the lanes (none asked), the reasons errors give (R157).
    let mut whys = Vec::new();
    for _ in 0..r.u32()? {
        let index = r.u32()? as usize;
        let place = *positions.get(index).ok_or(Refused::Bytes)?;
        if r.u8()? != 1 {
            return Err(Refused::Bytes);
        }
        let code = r.text()?.to_string();
        let function = match r.u8()? {
            kind::EMPTY => None,
            kind::TEXT => Some(r.text()?.to_string()),
            _ => return Err(Refused::Bytes),
        };
        let _argument = r.u32()?;
        for _ in 0..r.u32()? {
            let _flags = r.u8()?;
            match r.u8()? {
                kind::EMPTY => {}
                kind::NUMBER | kind::DATETIME | kind::DURATION => {
                    r.take(8)?;
                }
                kind::TEXT | kind::TIME | kind::DATE => {
                    r.take(4)?;
                }
                kind::BOOLEAN => {
                    r.u8()?;
                }
                _ => return Err(Refused::Bytes),
            }
        }
        let _received = r.u8()?;
        whys.push(Why {
            row: place / width.max(1),
            column: place % width.max(1),
            function,
            code,
        });
    }
    Ok((cells, whys))
}

/// The file bytes a `save` answered.
pub fn saved(answer: &[u8]) -> Read<Vec<u8>> {
    let mut r = Reader::open(answer)?;
    let (_, mut s) = r.section()?.ok_or(Refused::Bytes)?;
    s.status()?;
    let n = s.u32()? as usize;
    Ok(s.take(n)?.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_engine_reads_what_this_writes() {
        let ops = vec![
            Op::AddSheet {
                name: "Sales".into(),
            },
            Op::AddBlock,
            Op::RenameBlock {
                block: Block::New(1),
                name: "Sales".into(),
            },
            Op::MakeGrid {
                block: Block::New(1),
            },
            Op::MoveBlock {
                block: Block::New(1),
                layout: Value::Object(vec![
                    ("x".into(), Value::Number(8.0)),
                    ("rows".into(), Value::List(vec![Value::Number(32.0)])),
                ]),
            },
            Op::SetProperty {
                block: Block::New(1),
                key: "_look".into(),
                value: Value::Object(vec![("frozen_rows".into(), Value::Number(1.0))]),
            },
            Op::SetValue {
                block: Block::New(1),
                row: 0,
                column: 0,
                value: Value::Number(2.0),
            },
            Op::SetValue {
                block: Block::New(1),
                row: 1,
                column: 0,
                value: Value::Error(ErrorKind::NotAvailable),
            },
            Op::SetFormula {
                block: Block::New(1),
                row: 0,
                column: 1,
                text: "=A1*21".into(),
            },
            Op::SetFormula {
                block: Block::New(1),
                row: 1,
                column: 1,
                text: "=YEAR(A1)".into(),
            },
        ];
        let message = apply(&ops, None, 7);
        let mut keys = siffra_engine::Keys::default();
        let (id, _) =
            siffra_engine::wire::request::read_request(&message, &mut keys).expect("reads");
        assert_eq!(id, 7);
        let mut engine = crate::engine::new_engine();
        let answer = engine.answer(&message);
        let made = applied(&answer).expect("applies");
        assert_eq!(made.len(), 2);
        let block = made[1];
        let answer = engine.answer(&windows(&[(block, (0, 1), (0, 1))], 8));
        let mut found = windows_answer(&answer, &[2]).expect("reads");
        let (cells, whys) = found.remove(0).expect("a window");
        assert_eq!(
            cells,
            vec![
                (0, 0, Drawn::Number(2.0)),
                (0, 1, Drawn::Number(42.0)),
                (1, 0, Drawn::Error(ErrorKind::NotAvailable)),
                (1, 1, Drawn::Error(ErrorKind::Value)),
            ]
        );
        // A number where a date is expected says so.
        assert_eq!(
            whys,
            vec![Why {
                row: 1,
                column: 1,
                function: Some("YEAR".into()),
                code: "expected_date".into(),
            }]
        );
        // A window wider than the Grid: positions count across the window.
        let answer = engine.answer(&windows(&[(block, (0, 3), (0, 3))], 10));
        let (cells, _) = windows_answer(&answer, &[4])
            .expect("reads")
            .remove(0)
            .expect("a window");
        assert_eq!(cells[2], (1, 0, Drawn::Error(ErrorKind::NotAvailable)));
        let file = saved(&engine.answer(&save(true, 9))).expect("saves");
        assert!(file.starts_with(b"GRID") || !file.is_empty());
    }

    #[test]
    fn a_refused_apply_says_why() {
        let ops = vec![
            Op::AddBlock,
            Op::RenameBlock {
                block: Block::New(0),
                name: "A1".into(),
            },
        ];
        let mut engine = crate::engine::new_engine();
        let answer = engine.answer(&apply(&ops, None, 1));
        let refused = applied(&answer).unwrap_err();
        assert_eq!(refused.name(), "invalid_block_name");
    }
}
