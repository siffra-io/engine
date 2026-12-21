//! R193: the workbook file's numbers. Every count, length, id and position
//! is an unsigned LEB128 varint of at most 10 bytes; a signed one is
//! zigzagged first; fixed numbers are little-endian. Anything that doesn't
//! read is damage (`damaged_file`, R199).

use crate::error::EngineError;

/// Bytes being written.
#[derive(Default)]
pub(super) struct FileWriter {
    pub(super) bytes: Vec<u8>,
}

impl FileWriter {
    pub(super) fn u8(&mut self, v: u8) {
        self.bytes.push(v);
    }

    pub(super) fn var(&mut self, mut v: u64) {
        while v >= 0x80 {
            self.bytes.push((v as u8) | 0x80);
            v >>= 7;
        }
        self.bytes.push(v as u8);
    }

    pub(super) fn count(&mut self, n: usize) {
        self.var(n as u64);
    }

    pub(super) fn signed(&mut self, v: i64) {
        self.var(((v << 1) ^ (v >> 63)) as u64);
    }

    pub(super) fn f64(&mut self, v: f64) {
        self.bytes.extend(v.to_bits().to_le_bytes());
    }

    pub(super) fn raw(&mut self, bytes: &[u8]) {
        self.bytes.extend_from_slice(bytes);
    }

    /// Length, then the bytes.
    pub(super) fn blob(&mut self, bytes: &[u8]) {
        self.count(bytes.len());
        self.raw(bytes);
    }
}

/// Bytes being read. Every miss is `damaged_file`.
pub(super) struct FileReader<'a> {
    data: &'a [u8],
    pub(super) at: usize,
}

pub(super) fn damaged<T>() -> Result<T, EngineError> {
    Err(EngineError::DamagedFile)
}

impl<'a> FileReader<'a> {
    pub(super) fn new(data: &'a [u8]) -> FileReader<'a> {
        FileReader { data, at: 0 }
    }

    pub(super) fn done(&self) -> bool {
        self.at >= self.data.len()
    }

    /// What is left to read.
    pub(super) fn left(&self) -> usize {
        self.data.len().saturating_sub(self.at)
    }

    pub(super) fn u8(&mut self) -> Result<u8, EngineError> {
        let byte = *self.data.get(self.at).ok_or(EngineError::DamagedFile)?;
        self.at += 1;
        Ok(byte)
    }

    pub(super) fn var(&mut self) -> Result<u64, EngineError> {
        let mut v = 0u64;
        for shift in (0..70).step_by(7) {
            let byte = self.u8()?;
            if shift == 63 && byte > 1 {
                return damaged();
            }
            v |= u64::from(byte & 0x7f) << shift;
            if byte < 0x80 {
                return Ok(v);
            }
        }
        damaged()
    }

    pub(super) fn u32(&mut self) -> Result<u32, EngineError> {
        u32::try_from(self.var()?).map_err(|_| EngineError::DamagedFile)
    }

    /// A count of things that each take at least one byte: never more than
    /// what is left, so a damaged count can't ask for a huge allocation.
    pub(super) fn count(&mut self) -> Result<usize, EngineError> {
        let n = usize::try_from(self.var()?).map_err(|_| EngineError::DamagedFile)?;
        if n > self.left() {
            return damaged();
        }
        Ok(n)
    }

    pub(super) fn signed(&mut self) -> Result<i64, EngineError> {
        let v = self.var()?;
        Ok(((v >> 1) as i64) ^ -((v & 1) as i64))
    }

    pub(super) fn f64(&mut self) -> Result<f64, EngineError> {
        let bytes = self.take(8)?;
        Ok(f64::from_bits(u64::from_le_bytes(
            bytes.try_into().map_err(|_| EngineError::DamagedFile)?,
        )))
    }

    pub(super) fn take(&mut self, n: usize) -> Result<&'a [u8], EngineError> {
        let end = self
            .at
            .checked_add(n)
            .filter(|&end| end <= self.data.len())
            .ok_or(EngineError::DamagedFile)?;
        let out = &self.data[self.at..end];
        self.at = end;
        Ok(out)
    }

    pub(super) fn blob(&mut self) -> Result<&'a [u8], EngineError> {
        let n = self.count()?;
        self.take(n)
    }

    pub(super) fn text(&mut self) -> Result<&'a str, EngineError> {
        std::str::from_utf8(self.blob()?).map_err(|_| EngineError::DamagedFile)
    }

    /// The rest, which must be all read: a chunk with bytes left over is
    /// damage.
    pub(super) fn end(&self) -> Result<(), EngineError> {
        if self.done() { Ok(()) } else { damaged() }
    }
}

/// CRC-32 as zlib and PNG compute it (R193).
/// The CRC-32 table, built at compile time: no global state (R131).
const CRC_TABLE: [u32; 256] = crc_table();

const fn crc_table() -> [u32; 256] {
    let mut table = [0u32; 256];
    let mut n = 0;
    while n < 256 {
        let mut c = n as u32;
        let mut bit = 0;
        while bit < 8 {
            c = if c & 1 != 0 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 };
            bit += 1;
        }
        table[n] = c;
        n += 1;
    }
    table
}

pub(super) fn crc32(bytes: &[u8]) -> u32 {
    let table = &CRC_TABLE;
    let mut crc = !0u32;
    for &byte in bytes {
        crc = table[((crc ^ u32::from(byte)) & 0xff) as usize] ^ (crc >> 8);
    }
    !crc
}

/// 64-bit FNV-1a, for the results stamp (R198).
#[derive(Clone, Copy)]
pub(super) struct Fnv(pub(super) u64);

impl Fnv {
    pub(super) fn new() -> Fnv {
        Fnv(0xcbf2_9ce4_8422_2325)
    }

    pub(super) fn add(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.0 ^= u64::from(byte);
            self.0 = self.0.wrapping_mul(0x0100_0000_01b3);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn r193_crc32_is_zlibs() {
        assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
    }

    #[test]
    fn r193_varints_round_trip_and_refuse_overlong() {
        let mut out = FileWriter::default();
        for v in [0, 1, 127, 128, 300, u64::from(u32::MAX), u64::MAX] {
            out.var(v);
        }
        out.signed(-5);
        let mut r = FileReader::new(&out.bytes);
        for v in [0, 1, 127, 128, 300, u64::from(u32::MAX), u64::MAX] {
            assert_eq!(r.var().unwrap(), v);
        }
        assert_eq!(r.signed().unwrap(), -5);
        assert!(FileReader::new(&[0xff; 11]).var().is_err());
        assert!(FileReader::new(&[0x80]).var().is_err());
    }
}
