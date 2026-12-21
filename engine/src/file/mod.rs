//! R192–R200: the workbook file, `.grid`. `save` writes the document as a
//! chunked binary container (R193) and `open` builds a document from one.
//! The file holds what the document means, never the engine's own
//! structures (R192, F1).

#[cfg(feature = "bench")]
pub(crate) mod bench;
mod build;
mod bytes;
mod cells;
mod compact;
pub(crate) mod container;
mod dump;
mod read;
mod refs;
mod results;
pub(crate) mod upgrade;
mod values_in;
mod values_out;
mod write;

use crate::document::Document;
use crate::error::EngineError;
use crate::functions::Functions;
#[cfg(test)]
pub(crate) use build::compile_at;
#[cfg(test)]
pub(crate) use cells::read_formulas;
pub(crate) use container::Chunk;
pub(crate) use container::MAJOR;
#[cfg(test)]
pub(crate) use container::{DERIVED, MINOR, MUST, SAFE, frame, write_version};
pub use dump::dump;

/// What the engine keeps of the file it opened, for the next save (R197).
#[derive(Clone, Debug, Default)]
pub(crate) struct KeptFile {
    /// The opened file's version and chunks as read, when there was one.
    file: Option<(u16, u16, Vec<Chunk>)>,
    /// The chunks it didn't know.
    unknown: Vec<Chunk>,
    /// Known chunks that held a value of a kind it didn't know.
    newer: u32,
    /// Whether the document changed since it was opened.
    pub(crate) edited: bool,
}

/// What `open` answers besides the document (R199).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OpenInfo {
    /// The file's major format version.
    pub major: u16,
    /// The file's minor format version.
    pub minor: u16,
    /// 0 the file had no results, 1 used, 2 dropped (R198).
    pub results: u8,
    /// Unknown parts kept.
    pub kept: u32,
    /// Parts a save after an edit can't keep (R197).
    pub at_risk: u32,
}

/// What `save` answers (R199): the file's bytes, and how many parts of the
/// opened file it left out (R197).
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Saved {
    /// The `.grid` file.
    pub bytes: Vec<u8>,
    /// How many parts of the opened file the save left out.
    pub left_out: u32,
}

/// The file's length, not its bytes: `tools/grid-dump` prints a file (R113).
impl std::fmt::Debug for Saved {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Saved")
            .field("bytes", &format_args!("{} bytes", self.bytes.len()))
            .field("left_out", &self.left_out)
            .finish()
    }
}

impl KeptFile {
    /// R197: the parts a save after an edit leaves out.
    fn at_risk(&self) -> u32 {
        let chunks = self
            .unknown
            .iter()
            .filter(|chunk| !chunk.derived() && !chunk.safe())
            .count();
        chunks as u32 + self.newer
    }
}

/// R192, R197, R198: the document's file. `opened` is what is kept of the
/// file it came from. Answers the bytes and how many parts were left out.
pub(crate) fn save(doc: &Document, functions: &Functions, results: bool, opened: &KeptFile) -> Saved {
    let (major, minor, mut chunks, formula_cells, left_out) = match &opened.file {
        // Nothing edited: the file's own chunks as they were, so nothing this
        // engine doesn't understand changes (R197).
        Some((major, minor, chunks)) if !opened.edited => {
            let kept: Vec<Chunk> = chunks.iter().filter(|chunk| &chunk.tag != b"RSLT").cloned().collect();
            (*major, *minor, kept, cells::formula_cells(doc), 0)
        }
        _ => {
            let written = write::chunks(doc, functions);
            let mut chunks = written.chunks;
            chunks.extend(
                opened
                    .unknown
                    .iter()
                    .filter(|chunk| chunk.safe() && !chunk.derived())
                    .cloned(),
            );
            (MAJOR, container::MINOR, chunks, written.formula_cells, opened.at_risk())
        }
    };
    if results {
        let rslt = results::chunk(doc, functions, &chunks, &formula_cells);
        chunks.push(rslt);
    }
    Saved {
        bytes: container::write_version(&chunks, major, minor),
        left_out,
    }
}

/// R199: a document from a file's bytes, with what is kept of the file and
/// what the app is told. Nothing is calculated: the app drives the first
/// recalculation (R186), and saved results read stale until then (R198).
pub(crate) fn open(bytes: &[u8], functions: &Functions) -> Result<(Document, KeptFile, OpenInfo), EngineError> {
    let framed = container::frame(bytes)?;
    if framed.major > MAJOR {
        return Err(EngineError::NewerFile);
    }
    // R231: a public beta file is upgraded first; the app is told the
    // version the file had.
    let (major, minor) = (framed.major, framed.minor);
    let framed = upgrade::upgrade(framed)?;
    let mut keys = crate::address::Keys::default();
    let mut parts = read::parts(&framed, &mut keys)?;
    let results_raw = parts.results.take();
    let unknown = std::mem::take(&mut parts.unknown);
    let newer = parts.newer;
    let mut doc = build::build(parts, keys, functions)?;
    let mut info = OpenInfo {
        major,
        minor,
        ..OpenInfo::default()
    };
    if let Some(raw) = results_raw {
        // The formula cells in the order `CELS` lists them, as the save
        // that wrote `RSLT` saw them.
        let cells = cells::formula_cells(&doc);
        info.results = match results::prefill(&mut doc, &raw, &framed.chunks, &cells) {
            Ok(true) => 1,
            Ok(false) | Err(_) => 2,
        };
    }
    let opened = KeptFile {
        file: Some((framed.major, framed.minor, framed.chunks)),
        unknown,
        newer,
        edited: false,
    };
    info.kept = opened.unknown.len() as u32;
    info.at_risk = opened.at_risk();
    Ok((doc, opened, info))
}
