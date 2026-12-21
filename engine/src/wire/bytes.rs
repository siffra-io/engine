//! R110: the bytes of one message. A 16-byte header, the text table, then the
//! body: sections, each starting on an 8-byte line. Numbers are
//! little-endian.
//!
//! Reading never panics: every read is checked against the bytes there are,
//! and anything that doesn't read answers `unspecified`.

use std::collections::HashMap;

use crate::error::{EngineError, Question};

/// "GE2": the format's mark (R110).
pub(crate) const MARK: [u8; 3] = *b"GE2";

/// The format's version byte (R110, R120).
pub(crate) const VERSION: u8 = 1;

/// The header's size in bytes (R110).
pub(crate) const HEADER: usize = 16;

/// A message that doesn't read.
pub(crate) const fn malformed() -> EngineError {
    EngineError::Unspecified(Question::Malformed)
}

/// The next multiple of 8 (R110).
pub(crate) const fn line(at: usize) -> usize {
    (at + 7) & !7
}

/// Writes one message: the body as it goes, and every piece of text once
/// into the text table (R110, R111).
#[derive(Debug, Default)]
pub struct ByteWriter {
    body: Vec<u8>,
    words: Vec<u8>,
    ends: Vec<u32>,
    seen: HashMap<String, u32>,
    /// Set once something didn't fit its 4 bytes: `finish` then fails.
    too_big: bool,
}

impl ByteWriter {
    pub fn new() -> ByteWriter {
        ByteWriter::default()
    }

    pub fn u8(&mut self, value: u8) {
        self.body.push(value);
    }

    pub fn u16(&mut self, value: u16) {
        self.body.extend(value.to_le_bytes());
    }

    pub fn u32(&mut self, value: u32) {
        self.body.extend(value.to_le_bytes());
    }

    pub fn u64(&mut self, value: u64) {
        self.body.extend(value.to_le_bytes());
    }

    pub fn i32(&mut self, value: i32) {
        self.body.extend(value.to_le_bytes());
    }

    pub fn f64(&mut self, value: f64) {
        self.body.extend(value.to_le_bytes());
    }

    /// A count, as 4 bytes. One that doesn't fit makes the message fail
    /// with `out_of_range` when it is finished (gate 7).
    pub fn count(&mut self, count: usize) {
        let fits = u32::try_from(count);
        self.too_big |= fits.is_err();
        self.u32(fits.unwrap_or(0));
    }

    pub fn bytes(&mut self, bytes: &[u8]) {
        self.body.extend_from_slice(bytes);
    }

    /// A piece of text, as its 4-byte number in the text table (R111). The
    /// same text is written into the table once.
    pub fn text(&mut self, text: &str) {
        let number = self.text_number(text);
        self.u32(number);
    }

    /// The number a piece of text has in the table, given one now if needed.
    pub fn text_number(&mut self, text: &str) -> u32 {
        if let Some(&number) = self.seen.get(text) {
            return number;
        }
        let number = self.ends.len() as u32;
        self.words.extend_from_slice(text.as_bytes());
        self.ends.push(self.words.len() as u32);
        self.seen.insert(text.to_string(), number);
        number
    }

    /// Pads the body with zeros to the next 8-byte line. The body starts on
    /// one, so this lines up with the whole message.
    pub fn align(&mut self) {
        self.body.resize(line(self.body.len()), 0);
    }

    /// Where the body is now, for a length written later.
    pub(crate) fn mark(&self) -> usize {
        self.body.len()
    }

    /// Drops what was written after an earlier mark.
    pub(crate) fn truncate(&mut self, at: usize) {
        self.body.truncate(at);
    }

    /// Writes a 4-byte number at an earlier mark.
    pub(crate) fn patch(&mut self, at: usize, value: u32) {
        self.body[at..at + 4].copy_from_slice(&value.to_le_bytes());
    }

    /// One section (R110): an 8-byte frame (the content's length, the part
    /// byte, three zeros), the content, then zeros to the next 8-byte line.
    pub fn section(&mut self, part: u8, content: impl FnOnce(&mut ByteWriter)) {
        self.align();
        let frame = self.mark();
        self.u32(0);
        self.bytes(&[part, 0, 0, 0]);
        let start = self.mark();
        content(self);
        let length = u32::try_from(self.mark() - start);
        self.too_big |= length.is_err();
        self.patch(frame, length.unwrap_or(0));
        self.align();
    }

    /// The whole message: header, text table, body (R110). A message with a
    /// count, length or offset past 4 bytes answers `out_of_range`.
    pub fn finish(mut self, kind: u16, request: u32) -> Result<Vec<u8>, EngineError> {
        self.align();
        let total = 8 + 4 * self.ends.len() + self.words.len() + self.body.len();
        if self.too_big || u32::try_from(total).is_err() {
            return Err(EngineError::OutOfRange);
        }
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
        Ok(message)
    }
}

/// A message's header (R110).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Header {
    pub kind: u16,
    pub request: u32,
}

/// Reads one message, every read checked (R110).
#[derive(Clone, Debug)]
pub struct ByteReader<'a> {
    bytes: &'a [u8],
    at: usize,
    end: usize,
    texts: Vec<&'a str>,
}

/// The request id of a message whose header may not read: its own when the
/// header is whole, 0 otherwise.
pub(crate) fn request_of(bytes: &[u8]) -> u32 {
    match bytes.get(8..12) {
        Some(id) if bytes.len() >= HEADER && bytes[..3] == MARK => u32::from_le_bytes([id[0], id[1], id[2], id[3]]),
        _ => 0,
    }
}

/// The kind in a message's header, if the header is whole and is ours.
pub(crate) fn kind_of(bytes: &[u8]) -> Option<u16> {
    (bytes.len() >= HEADER && bytes[..3] == MARK).then(|| u16::from_le_bytes([bytes[4], bytes[5]]))
}

impl<'a> ByteReader<'a> {
    /// Reads the header and the text table, leaving the reader at the first
    /// section. A wrong mark, version, flags or length answers `unspecified`.
    pub fn open(bytes: &'a [u8]) -> Result<(Header, ByteReader<'a>), EngineError> {
        if bytes.len() < HEADER || bytes[..3] != MARK || bytes[3] != VERSION {
            return Err(malformed());
        }
        let mut reader = ByteReader {
            bytes,
            at: 4,
            end: bytes.len(),
            texts: Vec::new(),
        };
        let kind = reader.u16()?;
        let flags = reader.u16()?;
        let request = reader.u32()?;
        let length = reader.u32()? as usize;
        if flags != 0 || HEADER.checked_add(length) != Some(bytes.len()) {
            return Err(malformed());
        }
        reader.read_texts()?;
        Ok((Header { kind, request }, reader))
    }

    fn read_texts(&mut self) -> Result<(), EngineError> {
        let count = self.u32()? as usize;
        if count > self.left() / 4 {
            return Err(malformed());
        }
        let mut ends = Vec::with_capacity(count + 1);
        for _ in 0..=count {
            ends.push(self.u32()? as usize);
        }
        let words = self.at;
        let total = *ends.last().ok_or_else(malformed)?;
        if ends[0] != 0 || total > self.end - words {
            return Err(malformed());
        }
        let mut texts = Vec::with_capacity(count);
        for pair in ends.windows(2) {
            let (start, end) = (pair[0], pair[1]);
            if end < start || end > total {
                return Err(malformed());
            }
            let text = std::str::from_utf8(&self.bytes[words + start..words + end]).map_err(|_| malformed())?;
            texts.push(text);
        }
        self.texts = texts;
        self.at = words + total;
        self.skip_to_line()
    }

    /// How many bytes are left in what is being read.
    pub fn left(&self) -> usize {
        self.end - self.at
    }

    pub fn is_done(&self) -> bool {
        self.at == self.end
    }

    fn take(&mut self, count: usize) -> Result<&'a [u8], EngineError> {
        if count > self.left() {
            return Err(malformed());
        }
        let bytes = &self.bytes[self.at..self.at + count];
        self.at += count;
        Ok(bytes)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], EngineError> {
        let mut out = [0u8; N];
        out.copy_from_slice(self.take(N)?);
        Ok(out)
    }

    /// The next byte, without reading it.
    pub fn peek(&self) -> Result<u8, EngineError> {
        if self.left() == 0 {
            return Err(malformed());
        }
        Ok(self.bytes[self.at])
    }

    pub fn u8(&mut self) -> Result<u8, EngineError> {
        Ok(self.take(1)?[0])
    }

    pub fn u16(&mut self) -> Result<u16, EngineError> {
        Ok(u16::from_le_bytes(self.array()?))
    }

    pub fn u32(&mut self) -> Result<u32, EngineError> {
        Ok(u32::from_le_bytes(self.array()?))
    }

    pub fn u64(&mut self) -> Result<u64, EngineError> {
        Ok(u64::from_le_bytes(self.array()?))
    }

    pub fn i32(&mut self) -> Result<i32, EngineError> {
        Ok(i32::from_le_bytes(self.array()?))
    }

    pub fn f64(&mut self) -> Result<f64, EngineError> {
        Ok(f64::from_le_bytes(self.array()?))
    }

    /// A count, as 4 bytes. Each thing counted takes at least `each` bytes,
    /// so a count larger than the bytes left can hold doesn't read.
    pub fn count(&mut self, each: usize) -> Result<usize, EngineError> {
        let count = self.u32()? as usize;
        if count.saturating_mul(each.max(1)) > self.left() {
            return Err(malformed());
        }
        Ok(count)
    }

    pub fn bytes(&mut self, count: usize) -> Result<&'a [u8], EngineError> {
        self.take(count)
    }

    /// A piece of text, by its number in the text table (R111).
    pub fn text(&mut self) -> Result<&'a str, EngineError> {
        let number = self.u32()? as usize;
        self.texts.get(number).copied().ok_or_else(malformed)
    }

    /// The text table, in order.
    pub fn texts(&self) -> &[&'a str] {
        &self.texts
    }

    /// Skips the padding to the next 8-byte line (R110).
    pub fn skip_to_line(&mut self) -> Result<(), EngineError> {
        let next = line(self.at);
        if next > self.end {
            return Err(malformed());
        }
        self.at = next;
        Ok(())
    }

    /// The next section, if there is one: its part byte and a reader for its
    /// content alone (R110).
    pub fn section(&mut self) -> Result<Option<(u8, ByteReader<'a>)>, EngineError> {
        if self.is_done() {
            return Ok(None);
        }
        let length = self.u32()? as usize;
        let [part, a, b, c] = self.array()?;
        if [a, b, c] != [0, 0, 0] || length > self.left() {
            return Err(malformed());
        }
        let content = ByteReader {
            bytes: self.bytes,
            at: self.at,
            end: self.at + length,
            texts: self.texts.clone(),
        };
        self.at += length;
        let next = line(self.at).min(self.end);
        self.at = next;
        Ok(Some((part, content)))
    }

    /// Every byte of a section's content must have been read (R110).
    pub fn done(&self) -> Result<(), EngineError> {
        if self.is_done() { Ok(()) } else { Err(malformed()) }
    }
}
