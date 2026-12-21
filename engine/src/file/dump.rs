//! R200: a `.grid` file as text, for people and tools (`tools/grid-dump`):
//! the header, each chunk with its flags, and each known chunk's contents.

use std::fmt::Write;

use crate::address::Keys;
use crate::error::EngineError;
use crate::file::cells::CellIn;
use crate::file::container::{self, Chunk};
use crate::file::read;
use crate::file::refs::Read;
use crate::file::results;

fn flags(chunk: &Chunk) -> String {
    let mut words = Vec::new();
    if chunk.must() {
        words.push("must-understand");
    }
    if chunk.derived() {
        words.push("derived");
    }
    if chunk.safe() {
        words.push("safe-to-copy");
    }
    if chunk.flags & !7 != 0 {
        words.push("unknown flags");
    }
    if words.is_empty() {
        "-".to_string()
    } else {
        words.join(", ")
    }
}

/// The file's bytes as text. A file that doesn't frame answers why; one
/// whose chunks frame but don't read is dumped as far as it frames.
pub fn dump(bytes: &[u8]) -> Result<String, EngineError> {
    let framed = container::frame(bytes)?;
    let mut out = String::new();
    let _ = writeln!(out, "GRID {}.{}, {} bytes", framed.major, framed.minor, bytes.len());
    for chunk in &framed.chunks {
        let codec = match chunk.codec {
            0 => "stored".to_string(),
            1 => "deflate".to_string(),
            other => format!("codec {other}"),
        };
        let _ = writeln!(
            out,
            "chunk {} [{}] {codec}, {} bytes, {} raw",
            String::from_utf8_lossy(&chunk.tag),
            flags(chunk),
            chunk.stored.len(),
            chunk.raw_len
        );
    }
    let mut keys = Keys::default();
    let parts = match read::parts(&framed, &mut keys) {
        Ok(parts) => parts,
        Err(error) => {
            let _ = writeln!(out, "\nthe chunks don't read: {error:?}");
            return Ok(out);
        }
    };
    if let Some(text) = framed.chunks.iter().find(|chunk| &chunk.tag == b"TEXT") {
        let texts = Read::of(&text.raw()?)?;
        let _ = writeln!(out, "\nTEXT: {} texts", texts.texts.len());
        for (index, text) in texts.texts.iter().enumerate() {
            let _ = writeln!(out, "  {index}: {text:?}");
        }
    }
    let [block, name, sheet, comment, style, rule] = parts.next;
    let _ = writeln!(
        out,
        "\nDOCU: next block {block}, name {name}, sheet {sheet}, comment {comment}, look {style}, rule {rule}"
    );
    for (id, name) in &parts.sheets {
        let _ = writeln!(out, "  sheet {id} {name:?}");
    }
    if !parts.sheet_states.is_empty() {
        let _ = writeln!(out, "\nSHET: {}", parts.sheet_states.len());
        for (id, hidden, color, locked) in &parts.sheet_states {
            let shown = if *hidden { "hidden" } else { "shown" };
            let locked = if *locked { ", locked" } else { "" };
            let _ = writeln!(out, "  sheet {id} {shown}, colour {color:?}{locked}");
        }
    }
    let _ = writeln!(out, "\nLOOK: {}", parts.looks.len());
    for (id, look) in &parts.looks {
        let _ = writeln!(out, "  {id}: {look:?}");
    }
    let _ = writeln!(out, "\nRULE: {}", parts.rules.len());
    for (id, rule) in &parts.rules {
        let _ = writeln!(out, "  {id}: {rule:?}");
    }
    let _ = writeln!(out, "\nBLCK: {}", parts.blocks.len());
    for (id, properties) in &parts.blocks {
        let _ = writeln!(out, "  block {id}");
        for (key, slot) in properties {
            match slot.value() {
                Some(crate::value::Value::Grid(grid)) => {
                    let _ = writeln!(
                        out,
                        "    {key}: Grid, line looks {:?} {:?}, sizes {:?} {:?}, rules {:?} {:?}",
                        grid.row_styles().collect::<Vec<_>>(),
                        grid.column_styles().collect::<Vec<_>>(),
                        grid.row_sizes().collect::<Vec<_>>(),
                        grid.column_sizes().collect::<Vec<_>>(),
                        grid.row_validations().collect::<Vec<_>>(),
                        grid.column_validations().collect::<Vec<_>>(),
                    );
                }
                _ => {
                    let _ = writeln!(out, "    {key}: {slot:?}");
                }
            }
        }
    }
    let _ = writeln!(out, "\nNAME: {}", parts.names.len());
    for (id, name, content) in &parts.names {
        let _ = writeln!(out, "  {id} {name:?}: {content:?}");
    }
    let _ = writeln!(out, "\nCMNT: {}", parts.comments.len());
    for (id, anchor, object) in &parts.comments {
        let _ = writeln!(out, "  {} at {anchor:?}: {object:?}", id.0);
    }
    if let Some((last, styles)) = &parts.named_styles {
        let _ = writeln!(out, "\nNSTY: {}, last id {last}", styles.len());
        for (id, name, look, removed) in styles {
            let _ = writeln!(
                out,
                "  {id} {name:?}: look {look}{}",
                if *removed { ", removed" } else { "" }
            );
        }
    }
    if let Some(settings) = &parts.settings {
        let _ = writeln!(out, "\nSETT: {settings:?}");
    }
    let _ = writeln!(out, "\nFMLA: {}", parts.formulas.len());
    for (index, (text, row, column)) in parts.formulas.iter().enumerate() {
        let at = crate::address::column_letters(*column);
        let _ = writeln!(out, "  {index}: {text} at {at}{}", row + 1);
    }
    let _ = writeln!(out, "\nCELS: {} blocks", parts.cells.len());
    for (id, cells) in &parts.cells {
        let _ = writeln!(out, "  block {id}: {} cells", cells.len());
        for (row, column, cell) in cells {
            let at = crate::address::column_letters(*column);
            match cell {
                CellIn::Slot(slot) => {
                    let _ = writeln!(out, "    {at}{} {slot:?}", row + 1);
                }
                CellIn::Formula(index, style, rule) => {
                    let _ = writeln!(out, "    {at}{} formula {index} look {style:?} rule {rule:?}", row + 1);
                }
            }
        }
    }
    if let Some(raw) = &parts.results {
        let stamp = raw
            .get(..8)
            .map(|bytes| u64::from_le_bytes(bytes.try_into().unwrap_or_default()));
        let ours = results::stamp(&framed.chunks);
        let _ = writeln!(
            out,
            "\nRSLT: {} bytes, stamp {:016x?}, this file and engine's {ours:016x}: {}",
            raw.len(),
            stamp,
            if stamp == Some(ours) {
                "used on open"
            } else {
                "dropped on open"
            }
        );
    }
    for chunk in &parts.unknown {
        let _ = writeln!(out, "\nunknown {}: kept as it is", String::from_utf8_lossy(&chunk.tag));
    }
    if parts.newer > 0 {
        let _ = writeln!(out, "\n{} chunks hold values of a newer kind", parts.newer);
    }
    Ok(out)
}
