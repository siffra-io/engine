//! R198: saved results, the derived chunk `RSLT`. It is first paint only:
//! a stamp says what it was worked out from, and a reader drops it unless
//! the stamp is its own.

use crate::address::{Address, Root, Step};
use crate::calc::Spill;
use crate::document::{BlockId, DATA, Document};
use crate::error::EngineError;
use crate::file::bytes::{FileReader, FileWriter, Fnv, damaged};
use crate::file::cells::{K_FORMULA, K_NONE, Lanes, LanesIn};
use crate::file::container::{Chunk, DERIVED};
use crate::file::refs::{Read, Texts, address, position, read_address, read_position};
use crate::file::values_in::Reader;
use crate::file::values_out::Writer;
use crate::functions::Functions;
use crate::graph::Rect;
use crate::value::Value;

/// The engine's build fingerprint (R198): a hash of its source, made when
/// it is built (`build.rs`).
pub(crate) const BUILD: &str = env!("GRID_ENGINE_BUILD");

/// The stamp: what the results were worked out from.
pub(crate) fn stamp(chunks: &[Chunk]) -> u64 {
    let mut hash = Fnv::new();
    for chunk in chunks.iter().filter(|chunk| !chunk.derived()) {
        hash.add(&chunk.tag);
        hash.add(&[chunk.flags, chunk.codec]);
        hash.add(&(chunk.stored.len() as u64).to_le_bytes());
        hash.add(&chunk.stored);
    }
    hash.add(BUILD.as_bytes());
    hash.0
}

/// A result fit to save: worked out and not waiting (R90), and a value the
/// file can hold.
fn saved(doc: &Document, at: &Address, fresh: bool) -> Option<Value> {
    let value = match doc.calc.results.get(at)? {
        Ok(value) => value.clone(),
        Err(_) => return None,
    };
    if matches!(value, Value::Function(_)) {
        return None;
    }
    if !fresh && doc.result(at).map_or(true, |computed| computed.stale) {
        return None;
    }
    Some(value)
}

fn cell_address(doc: &Document, block: BlockId, row: u32, column: u32) -> Option<Address> {
    let data = doc.keys().id(DATA)?;
    Some(
        Address::block(block)
            .then(Step::Key(data))
            .then(Step::Cell(row, column)),
    )
}

/// `RSLT` for a document whose other chunks are `chunks`.
pub(crate) fn chunk(
    doc: &Document,
    functions: &Functions,
    chunks: &[Chunk],
    formula_cells: &[(BlockId, u32, u32)],
) -> Chunk {
    let calc = &doc.calc;
    let fresh = calc.built && calc.marks.count() == 0 && calc.paused.is_none() && calc.moved.is_empty();
    let mut texts = Texts::default();
    let mut w = Writer {
        doc,
        functions,
        texts: &mut texts,
        own: None,
    };
    let mut lanes = Lanes::default();
    let mut kinds = FileWriter::default();
    let mut grid_cells = std::collections::HashSet::new();
    for &(block, row, column) in formula_cells {
        let at = cell_address(doc, block, row, column);
        if let Some(at) = &at {
            grid_cells.insert(at.clone());
        }
        match at.and_then(|at| saved(doc, &at, fresh)) {
            Some(value) => {
                w.own = Some(Root::Block(block));
                let kind = lanes.value(&mut w, &value);
                kinds.u8(kind);
            }
            None => kinds.u8(K_NONE),
        }
    }
    // Every other formula slot's result, by address.
    let mut others: Vec<(&Address, Value)> = calc
        .results
        .keys()
        .filter(|at| !grid_cells.contains(*at))
        .filter_map(|at| saved(doc, at, fresh).map(|value| (at, value)))
        .collect();
    others.sort_by(|a, b| a.0.cmp(b.0));
    let mut rest = FileWriter::default();
    rest.count(others.len());
    for (at, value) in &others {
        address(&mut rest, w.texts, doc.keys(), at);
        w.own = match at.root {
            Root::Block(_) => Some(at.root),
            Root::Name(_) => None,
        };
        w.value(&mut rest, value);
    }
    let mut spills = FileWriter::default();
    let all: Vec<(&Address, &(u32, u32), &Spill)> = calc
        .spills
        .iter()
        .flat_map(|(grid, spills)| spills.iter().map(move |(anchor, spill)| (grid, anchor, spill)))
        .collect();
    spills.count(all.len());
    for (grid, &(row, column), spill) in all {
        address(&mut spills, w.texts, doc.keys(), grid);
        position(&mut spills, row);
        position(&mut spills, column);
        position(&mut spills, spill.area.rows.1);
        position(&mut spills, spill.area.columns.1);
        spills.u8(u8::from(spill.placed));
    }
    // The lanes' kinds are this chunk's own: one per formula cell.
    let mut out = FileWriter::default();
    out.raw(&stamp(chunks).to_le_bytes());
    out.blob(BUILD.as_bytes());
    out.blob(&texts.chunk());
    out.blob(&kinds.bytes);
    out.blob(&lanes.finish());
    out.raw(&rest.bytes);
    out.raw(&spills.bytes);
    Chunk::new(*b"RSLT", DERIVED, &out.bytes)
}

/// Puts the saved results in place, if the stamp is this file's and this
/// engine's (R198). Answers whether they were used.
pub(crate) fn prefill(
    doc: &mut Document,
    raw: &[u8],
    chunks: &[Chunk],
    formula_cells: &[(BlockId, u32, u32)],
) -> Result<bool, EngineError> {
    let mut r = FileReader::new(raw);
    let stamped = u64::from_le_bytes(r.take(8)?.try_into().map_err(|_| EngineError::DamagedFile)?);
    let build = r.text()?;
    if stamped != stamp(chunks) || build != BUILD {
        return Ok(false);
    }
    let texts = Read::of(r.blob()?)?;
    let mut kinds = FileReader::new(r.blob()?);
    let mut lanes = LanesIn::new(r.blob()?)?;
    let mut keys = doc.keys.clone();
    let mut reader = Reader {
        texts: &texts,
        keys: &mut keys,
        newer: false,
    };
    let mut results = Vec::new();
    for &(block, row, column) in formula_cells {
        let kind = kinds.u8()?;
        if kind == K_NONE {
            continue;
        }
        if kind == K_FORMULA {
            return damaged();
        }
        let value = lanes.value(kind, &mut reader)?;
        if let Some(at) = cell_address(doc, block, row, column) {
            results.push((at, value));
        }
    }
    kinds.end()?;
    lanes.end()?;
    let n = r.count()?;
    for _ in 0..n {
        let at = read_address(&mut r, &texts, reader.keys)?;
        let value = reader.value(&mut r)?;
        results.push((at, value));
    }
    let n = r.count()?;
    let mut spills = Vec::with_capacity(n);
    for _ in 0..n {
        let grid = read_address(&mut r, &texts, reader.keys)?;
        let (row, column) = (read_position(&mut r)?, read_position(&mut r)?);
        let (last_row, last_column) = (read_position(&mut r)?, read_position(&mut r)?);
        let placed = r.u8()? == 1;
        let area = Rect {
            rows: (row, last_row),
            columns: (column, last_column),
        };
        spills.push((grid, (row, column), Spill { area, placed }));
    }
    r.end()?;
    doc.keys = keys;
    for (at, value) in results {
        doc.calc.results.insert(at, Ok(value));
    }
    for (grid, anchor, spill) in spills {
        doc.calc.spills.entry(grid).or_default().insert(anchor, spill);
    }
    Ok(true)
}
