//! R193: the container. An 8-byte header (`GRID`, major and minor version),
//! then chunks: tag, flags, codec, length before compression, stored
//! length, stored bytes, and a CRC-32 over everything from the tag on.

use crate::error::EngineError;
use crate::file::bytes::{FileReader, FileWriter, crc32, damaged};

pub(crate) const MAGIC: &[u8; 4] = b"GRID";
/// Before launch the format is 0.x: every change adds one to the minor
/// and, from the first public beta version on, a step to the upgrade
/// chain (R231; `upgrade.rs`). Major 1 starts at launch.
pub(crate) const MAJOR: u16 = 0;
pub(crate) const MINOR: u16 = 9;

/// Flag bits (R193).
pub(crate) const MUST: u8 = 1;
pub(crate) const DERIVED: u8 = 2;
pub(crate) const SAFE: u8 = 4;

/// Codecs (R193): 1.0 has one.
const STORED: u8 = 0;
const DEFLATE: u8 = 1;

/// A chunk this small is stored as it is: deflate would only add bytes.
const SMALL: usize = 64;

/// The most one chunk may hold before compression: no 1.0 writer comes
/// near it, and a damaged length can't ask for more.
const MOST: u64 = 1 << 31;

/// One chunk as it sits in the file, its stored bytes kept so a save can
/// write it back unchanged (R197).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Chunk {
    pub(crate) tag: [u8; 4],
    pub(crate) flags: u8,
    pub(crate) codec: u8,
    pub(crate) raw_len: u64,
    pub(crate) stored: Vec<u8>,
}

impl Chunk {
    /// A chunk holding `raw`, deflated when that makes it smaller.
    pub(crate) fn new(tag: [u8; 4], flags: u8, raw: &[u8]) -> Chunk {
        let deflated = (raw.len() >= SMALL).then(|| miniz_oxide::deflate::compress_to_vec(raw, 6));
        let (codec, stored) = match deflated {
            Some(bytes) if bytes.len() < raw.len() => (DEFLATE, bytes),
            _ => (STORED, raw.to_vec()),
        };
        Chunk {
            tag,
            flags,
            codec,
            raw_len: raw.len() as u64,
            stored,
        }
    }

    pub(crate) fn must(&self) -> bool {
        self.flags & MUST != 0
    }

    pub(crate) fn derived(&self) -> bool {
        self.flags & DERIVED != 0
    }

    pub(crate) fn safe(&self) -> bool {
        self.flags & SAFE != 0
    }

    /// Whether this reader knows the chunk's codec. One it doesn't makes
    /// the whole chunk unknown (R193).
    pub(crate) fn known_codec(&self) -> bool {
        matches!(self.codec, STORED | DEFLATE)
    }

    /// The bytes before compression. Ones that don't inflate to exactly
    /// the stated length are damage.
    pub(crate) fn raw(&self) -> Result<Vec<u8>, EngineError> {
        let raw = match self.codec {
            STORED => self.stored.clone(),
            DEFLATE => {
                let limit = usize::try_from(self.raw_len).map_err(|_| EngineError::DamagedFile)?;
                miniz_oxide::inflate::decompress_to_vec_with_limit(&self.stored, limit)
                    .map_err(|_| EngineError::DamagedFile)?
            }
            _ => return Err(EngineError::NewerFile),
        };
        if raw.len() as u64 != self.raw_len {
            return damaged();
        }
        Ok(raw)
    }

    fn write(&self, out: &mut FileWriter) {
        let start = out.bytes.len();
        out.raw(&self.tag);
        out.u8(self.flags);
        out.u8(self.codec);
        out.var(self.raw_len);
        out.blob(&self.stored);
        let crc = crc32(&out.bytes[start..]);
        out.raw(&crc.to_le_bytes());
    }
}

/// A file as framed: its version and its chunks, each checked.
#[derive(Clone, Debug)]
pub(crate) struct Framed {
    pub(crate) major: u16,
    pub(crate) minor: u16,
    pub(crate) chunks: Vec<Chunk>,
}

/// The file's bytes, at the version this engine writes.
#[cfg(test)]
pub(crate) fn write(chunks: &[Chunk]) -> Vec<u8> {
    write_version(chunks, MAJOR, MINOR)
}

pub(crate) fn write_version(chunks: &[Chunk], major: u16, minor: u16) -> Vec<u8> {
    let mut out = FileWriter::default();
    out.raw(MAGIC);
    out.raw(&major.to_le_bytes());
    out.raw(&minor.to_le_bytes());
    for chunk in chunks {
        chunk.write(&mut out);
    }
    out.bytes
}

/// Reads the header and frames every chunk, checking each CRC. Says
/// nothing yet about what the chunks hold.
pub(crate) fn frame(data: &[u8]) -> Result<Framed, EngineError> {
    if data.len() < 4 || &data[..4] != MAGIC {
        return Err(EngineError::NotAGridFile);
    }
    let mut r = FileReader::new(data);
    r.take(4)?;
    let major = u16::from_le_bytes(r.take(2)?.try_into().map_err(|_| EngineError::DamagedFile)?);
    let minor = u16::from_le_bytes(r.take(2)?.try_into().map_err(|_| EngineError::DamagedFile)?);
    let mut chunks = Vec::new();
    while !r.done() {
        let start = r.at;
        let tag: [u8; 4] = r.take(4)?.try_into().map_err(|_| EngineError::DamagedFile)?;
        let flags = r.u8()?;
        let codec = r.u8()?;
        let raw_len = r.var()?;
        let stored = r.blob()?.to_vec();
        let covered = crc32(&data[start..r.at]);
        let crc = u32::from_le_bytes(r.take(4)?.try_into().map_err(|_| EngineError::DamagedFile)?);
        if crc != covered || raw_len > MOST || !tag.iter().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit()) {
            return damaged();
        }
        chunks.push(Chunk {
            tag,
            flags,
            codec,
            raw_len,
            stored,
        });
    }
    Ok(Framed { major, minor, chunks })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn r193_a_chunk_round_trips_and_deflates_when_smaller() {
        let raw = vec![7u8; 4096];
        let file = write(&[Chunk::new(*b"TEXT", MUST, &raw), Chunk::new(*b"DOCU", MUST, b"ab")]);
        assert_eq!(&file[..8], b"GRID\x00\x00\x09\x00");
        let framed = frame(&file).unwrap();
        assert_eq!((framed.major, framed.minor), (MAJOR, MINOR));
        assert_eq!(framed.chunks[0].codec, DEFLATE);
        assert_eq!(framed.chunks[0].raw().unwrap(), raw);
        assert_eq!(framed.chunks[1].codec, STORED);
        assert_eq!(framed.chunks[1].raw().unwrap(), b"ab");
    }

    #[test]
    fn r193_the_crc_covers_the_chunk_header() {
        let mut file = write(&[Chunk::new(*b"DOCU", MUST, b"ab")]);
        // Flip the must-understand flag: the chunk header is covered too.
        file[12] ^= MUST;
        assert_eq!(frame(&file).unwrap_err(), EngineError::DamagedFile);
        assert_eq!(frame(b"PK\x03\x04").unwrap_err(), EngineError::NotAGridFile);
        let file = write(&[Chunk::new(*b"DOCU", MUST, b"ab")]);
        assert_eq!(frame(&file[..file.len() - 1]).unwrap_err(), EngineError::DamagedFile);
    }
}
