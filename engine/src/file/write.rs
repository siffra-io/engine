//! R192–R196: a document written as the chunks of 1.0, in order: `TEXT`,
//! `DOCU`, `SHET` when a sheet is hidden, coloured or locked (R218, R223), `LOOK`, `RULE`, `BLCK`, `NAME`, `CMNT`, `FMLA`, `CELS`.

use crate::address::Root;
use crate::document::Document;
use crate::file::bytes::FileWriter;
use crate::file::cells;
use crate::file::compact::used;
use crate::file::container::{Chunk, MUST};
use crate::file::refs::{Texts, reference};
use crate::file::values_out::Writer;
use crate::functions::Functions;
use crate::names::Named;
use crate::slot::{StyleId, ValidationId};
use crate::styles::PartKind;

/// The document's chunks, and the formula cells in the order `CELS` lists
/// them (for `RSLT`, R198).
pub(crate) struct Chunks {
    pub(crate) chunks: Vec<Chunk>,
    pub(crate) formula_cells: Vec<(crate::document::BlockId, u32, u32)>,
}

pub(crate) fn chunks(doc: &Document, functions: &Functions) -> Chunks {
    let mut texts = Texts::default();
    let mut w = Writer {
        doc,
        functions,
        texts: &mut texts,
        own: None,
    };
    let docu = docu(doc, &mut w);
    let shet = shet(doc, &mut w);
    let used = used(doc);
    let look = looks(doc, &mut w, &used.styles);
    let mut rule = FileWriter::default();
    rule.count(
        used.validations
            .iter()
            .filter(|&&id| doc.validations().contains(ValidationId(id)))
            .count(),
    );
    for &id in &used.validations {
        if let Some(object) = doc.validations().get(ValidationId(id)) {
            rule.var(id.into());
            w.object(&mut rule, object);
        }
    }
    let mut blck = FileWriter::default();
    blck.count(doc.blocks().count());
    for (id, block) in doc.blocks() {
        w.own = Some(Root::Block(id));
        blck.var(id.0);
        w.object(&mut blck, block.object());
    }
    w.own = None;
    let mut name = FileWriter::default();
    name.count(doc.names.len());
    for (id, item) in &doc.names {
        name.var(id.0.into());
        w.texts.text(&mut name, &item.name);
        match &item.content {
            Named::Value(slot) => {
                name.u8(0);
                w.slot(&mut name, slot);
            }
            Named::Reference(target) => {
                name.u8(1);
                reference(&mut name, w.texts, doc.keys(), target);
            }
        }
    }
    let mut cmnt = FileWriter::default();
    cmnt.count(doc.comments().count());
    for (id, comment) in doc.comments() {
        cmnt.var(id.0.into());
        reference(&mut cmnt, w.texts, doc.keys(), &comment.anchor);
        w.object(&mut cmnt, comment.object());
    }
    // R227: the named styles, when an id was ever given.
    let nsty = (doc.next_named_style > 0).then(|| {
        let mut nsty = FileWriter::default();
        nsty.var(doc.next_named_style.into());
        nsty.count(doc.named_styles().count());
        for (id, style) in doc.named_styles() {
            nsty.var(id.0.into());
            w.texts.text(&mut nsty, &style.name);
            nsty.var(style.look.0.into());
            nsty.u8(u8::from(style.removed));
        }
        nsty
    });
    // R224: the settings, when there are any.
    let sett = (!doc.settings().is_empty()).then(|| {
        let mut sett = FileWriter::default();
        w.object(&mut sett, doc.settings());
        sett
    });
    let written = cells::write(doc, &mut w);
    let mut chunks = vec![
        Chunk::new(*b"TEXT", MUST, &texts.chunk()),
        Chunk::new(*b"DOCU", MUST, &docu),
    ];
    if let Some(shet) = shet {
        chunks.push(Chunk::new(*b"SHET", 0, &shet));
    }
    chunks.push(Chunk::new(*b"LOOK", MUST, &look));
    if let Some(nsty) = &nsty {
        chunks.push(Chunk::new(*b"NSTY", MUST, &nsty.bytes));
    }
    chunks.extend([
        Chunk::new(*b"RULE", MUST, &rule.bytes),
        Chunk::new(*b"BLCK", MUST, &blck.bytes),
        Chunk::new(*b"NAME", MUST, &name.bytes),
        Chunk::new(*b"CMNT", MUST, &cmnt.bytes),
    ]);
    if let Some(sett) = &sett {
        chunks.push(Chunk::new(*b"SETT", 0, &sett.bytes));
    }
    chunks.push(Chunk::new(*b"FMLA", MUST, &written.formulas));
    for section in &written.sections {
        chunks.push(Chunk::new(*b"CELS", MUST, section));
    }
    Chunks {
        chunks,
        formula_cells: written.formula_cells,
    }
}

/// `DOCU`: the id counters, then the sheets in order.
fn docu(doc: &Document, w: &mut Writer<'_>) -> Vec<u8> {
    let mut out = FileWriter::default();
    for next in doc.next_ids() {
        out.var(next);
    }
    out.count(doc.sheets().len());
    for sheet in doc.sheets() {
        out.var(sheet.id.0.into());
        w.texts.text(&mut out, &sheet.name);
    }
    out.bytes
}

/// `SHET` (R218, R223): each sheet that is hidden, has a tab colour or is
/// locked, in tab order: its id, a byte (bit 0 hidden, bit 1 a colour
/// follows, bit 2 locked), and the colour. None when no sheet has any.
fn shet(doc: &Document, w: &mut Writer<'_>) -> Option<Vec<u8>> {
    let stated: Vec<_> = doc
        .sheets()
        .iter()
        .filter(|sheet| sheet.hidden || sheet.color.is_some() || sheet.locked)
        .collect();
    if stated.is_empty() {
        return None;
    }
    let mut out = FileWriter::default();
    out.count(stated.len());
    for sheet in stated {
        out.var(sheet.id.0.into());
        out.u8(u8::from(sheet.hidden) | u8::from(sheet.color.is_some()) << 1 | u8::from(sheet.locked) << 2);
        if let Some(color) = &sheet.color {
            w.texts.text(&mut out, color);
        }
    }
    Some(out.bytes)
}

/// `LOOK`: each kept look, its parts as a bit set then each present part.
fn looks(doc: &Document, w: &mut Writer<'_>, kept: &std::collections::BTreeSet<u32>) -> Vec<u8> {
    let styles = doc.styles();
    let present: Vec<u32> = kept
        .iter()
        .copied()
        .filter(|&id| styles.contains(StyleId(id)))
        .collect();
    let mut out = FileWriter::default();
    out.count(present.len());
    for id in present {
        let Some(look) = styles.look(StyleId(id)) else { continue };
        out.var(id.into());
        let parts = [look.font, look.fill, look.border, look.alignment, look.protection];
        let mut bits = 0u8;
        for (n, part) in parts.iter().enumerate() {
            if part.is_some() {
                bits |= 1 << n;
            }
        }
        if look.number_format.is_some() {
            bits |= 1 << 5;
        }
        // R227: based on a named style.
        if look.based_on.is_some() {
            bits |= 1 << 6;
        }
        out.u8(bits);
        for (kind, part) in PartKind::ALL.into_iter().zip(parts) {
            if let Some(object) = part.and_then(|part| styles.part(kind, part)) {
                w.object(&mut out, object);
            }
        }
        if let Some(code) = look.number_format.and_then(|format| styles.format(format)) {
            w.texts.text(&mut out, code);
        }
        if let Some(base) = look.based_on {
            out.var(base.0.into());
        }
    }
    out.bytes
}
