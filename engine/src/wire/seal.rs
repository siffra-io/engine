//! R102, R113: the sealed change record as bytes. The app keeps the bytes and
//! hands them back to `undo` or `redo`, but never reads inside them, so their
//! layout is the engine's own: every entry of the record with both its sides,
//! formulas as their compiled trees, ids and positions as numbers. The bytes
//! end with an 8-byte FNV-1a checksum of everything before it, so a record
//! that was cut or changed answers `record_mismatch` before anything inside
//! it is read (R104).
//!
//! Key ids are the document's own (R40): a record fits only the document
//! that made it, which the fit check (R104) already requires.

use crate::address::{Address, Reference, Root, Step};
use crate::comments::Comment;
use crate::document::Sheet;
use crate::formula::Infix;
use crate::limits::MAX_FORMULA_DEPTH;
use crate::lines::{Axis, LineShift};
use crate::named_styles::NamedStyle;
use crate::names::{Named, NamedItem};
use crate::record::{Entry, Record};
use crate::styles::Look;

/// The sealed record's own version byte.
pub(super) const SEAL_VERSION: u8 = 1;

/// How deep a sealed value or formula may nest: the limits (R90) plus room.
pub(super) const SEAL_DEPTH: usize = 2 * MAX_FORMULA_DEPTH + 8;

pub(super) fn checksum(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

/// A sealed record's bytes (R102).
pub(crate) fn seal(record: &Record) -> Vec<u8> {
    let mut w = Sealer {
        out: vec![SEAL_VERSION],
    };
    w.count(record.entries.len());
    for entry in &record.entries {
        w.entry(entry);
    }
    let sum = checksum(&w.out);
    w.out.extend(sum.to_le_bytes());
    w.out
}

pub(super) struct Sealer {
    pub(super) out: Vec<u8>,
}

impl Sealer {
    pub(super) fn u8(&mut self, v: u8) {
        self.out.push(v);
    }
    pub(super) fn u32(&mut self, v: u32) {
        self.out.extend(v.to_le_bytes());
    }
    pub(super) fn u64(&mut self, v: u64) {
        self.out.extend(v.to_le_bytes());
    }
    pub(super) fn i64(&mut self, v: i64) {
        self.out.extend(v.to_le_bytes());
    }
    pub(super) fn f64(&mut self, v: f64) {
        self.out.extend(v.to_bits().to_le_bytes());
    }
    pub(super) fn count(&mut self, n: usize) {
        self.u64(n as u64);
    }
    pub(super) fn bool(&mut self, v: bool) {
        self.u8(u8::from(v));
    }
    pub(super) fn text(&mut self, text: &str) {
        self.count(text.len());
        self.out.extend_from_slice(text.as_bytes());
    }
    pub(super) fn option_u32(&mut self, v: Option<u32>) {
        match v {
            None => self.u8(0),
            Some(v) => {
                self.u8(1);
                self.u32(v);
            }
        }
    }
    pub(super) fn option<T>(&mut self, v: Option<&T>, write: impl FnOnce(&mut Sealer, &T)) {
        match v {
            None => self.u8(0),
            Some(v) => {
                self.u8(1);
                write(self, v);
            }
        }
    }

    fn entry(&mut self, entry: &Entry) {
        match entry {
            Entry::Slot { at, key, before, after } => {
                self.u8(1);
                self.address(at);
                self.option(key.as_ref(), |w, (place, spelling)| {
                    w.count(*place);
                    w.text(spelling);
                });
                self.option(before.as_ref(), Sealer::slot);
                self.option(after.as_ref(), Sealer::slot);
            }
            Entry::Block { id, before, after } => {
                self.u8(2);
                self.u64(id.0);
                self.option(before.as_ref(), |w, block| w.object(block.object()));
                self.option(after.as_ref(), |w, block| w.object(block.object()));
            }
            Entry::Named { id, before, after } => {
                self.u8(3);
                self.u32(id.0);
                self.option(before.as_ref(), Sealer::named);
                self.option(after.as_ref(), Sealer::named);
            }
            Entry::Sheet {
                id,
                position,
                before,
                after,
            } => {
                self.u8(4);
                self.u32(id.0);
                self.count(*position);
                self.option(before.as_ref(), Sealer::sheet);
                self.option(after.as_ref(), Sealer::sheet);
            }
            Entry::Comment { id, before, after } => {
                self.u8(5);
                self.u32(id.0);
                self.option(before.as_ref(), Sealer::comment);
                self.option(after.as_ref(), Sealer::comment);
            }
            Entry::Look { id, before, after } => {
                self.u8(6);
                self.u32(id.0);
                self.option(before.as_ref(), Sealer::look);
                self.option(after.as_ref(), Sealer::look);
            }
            Entry::Validation { id, before, after } => {
                self.u8(7);
                self.u32(id.0);
                self.option(before.as_ref(), Sealer::object);
                self.option(after.as_ref(), Sealer::object);
            }
            Entry::Unresolved { name, before, after } => {
                self.u8(8);
                self.text(name);
                self.bool(*before);
                self.bool(*after);
            }
            Entry::Lines {
                block,
                axis,
                shift,
                removed,
            } => {
                self.u8(9);
                self.u64(block.0);
                self.axis(*axis);
                match *shift {
                    LineShift::Insert { at, count } => {
                        self.u8(0);
                        self.u32(at);
                        self.u32(count);
                    }
                    LineShift::Delete { at, count } => {
                        self.u8(1);
                        self.u32(at);
                        self.u32(count);
                    }
                }
                self.count(removed.cells.len());
                for ((row, column), slot) in &removed.cells {
                    self.u32(*row);
                    self.u32(*column);
                    self.slot(slot);
                }
                self.count(removed.styles.len());
                for (line, style) in &removed.styles {
                    self.u32(*line);
                    self.u32(style.0);
                }
                self.count(removed.sizes.len());
                for (line, size) in &removed.sizes {
                    self.u32(*line);
                    self.u32(*size);
                }
                self.count(removed.validations.len());
                for (line, validation) in &removed.validations {
                    self.u32(*line);
                    self.u32(validation.0);
                }
                self.count(removed.formulas.len());
                for ((row, column), formula) in &removed.formulas {
                    self.u32(*row);
                    self.u32(*column);
                    self.node(formula.tree());
                }
            }
            Entry::LineLook {
                block,
                axis,
                line,
                size,
                before,
                after,
            } => {
                self.u8(10);
                self.u64(block.0);
                self.axis(*axis);
                self.u32(*line);
                self.bool(*size);
                self.option_u32(*before);
                self.option_u32(*after);
            }
            Entry::LineValidation {
                block,
                axis,
                line,
                before,
                after,
            } => {
                self.u8(11);
                self.u64(block.0);
                self.axis(*axis);
                self.u32(*line);
                self.option_u32(*before);
                self.option_u32(*after);
            }
            Entry::NamedStyle { id, before, after } => {
                self.u8(13);
                self.u32(id.0);
                self.option(before.as_ref(), Sealer::named_style);
                self.option(after.as_ref(), Sealer::named_style);
            }
            Entry::Rows(entry) => {
                self.u8(14);
                self.rows_entry(entry);
            }
            Entry::FieldFormula(entry) => {
                self.u8(15);
                self.field_formula_entry(entry);
            }
            Entry::Settings { before, after } => {
                self.u8(12);
                self.object(before);
                self.object(after);
            }
        }
    }

    fn axis(&mut self, axis: Axis) {
        self.u8(match axis {
            Axis::Rows => 0,
            Axis::Columns => 1,
        });
    }

    fn root(&mut self, root: Root) {
        match root {
            Root::Block(id) => {
                self.u8(0);
                self.u64(id.0);
            }
            Root::Name(id) => {
                self.u8(1);
                self.u32(id.0);
            }
        }
    }

    pub(super) fn address(&mut self, address: &Address) {
        self.root(address.root);
        self.count(address.path.len());
        for step in &address.path {
            match *step {
                Step::Key(id) => {
                    self.u8(0);
                    self.u32(id.0);
                }
                Step::Item(i) => {
                    self.u8(1);
                    self.u32(i);
                }
                Step::Element(r, c) => {
                    self.u8(2);
                    self.u32(r);
                    self.u32(c);
                }
                Step::Cell(r, c) => {
                    self.u8(3);
                    self.u32(r);
                    self.u32(c);
                }
                Step::Field(f, r) => {
                    self.u8(4);
                    self.u32(f.0);
                    self.u32(r);
                }
            }
        }
    }

    fn reference(&mut self, reference: &Reference) {
        self.address(&reference.target);
        self.option(reference.range.as_ref(), |w, part| w.range(part));
        self.bool(reference.deleted);
    }

    fn named(&mut self, item: &NamedItem) {
        self.text(&item.name);
        match &item.content {
            Named::Value(slot) => {
                self.u8(0);
                self.slot(slot);
            }
            Named::Reference(reference) => {
                self.u8(1);
                self.reference(reference);
            }
        }
    }

    fn sheet(&mut self, sheet: &Sheet) {
        self.u32(sheet.id.0);
        self.text(&sheet.name);
        self.u8(u8::from(sheet.hidden));
        self.option(sheet.color.as_ref(), |sealer, color| sealer.text(color));
        self.u8(u8::from(sheet.locked));
    }

    fn comment(&mut self, comment: &Comment) {
        self.reference(&comment.anchor);
        self.object(comment.object());
    }

    fn look(&mut self, look: &Look) {
        for part in [look.font, look.fill, look.border, look.alignment, look.protection] {
            self.option_u32(part.map(|id| id.0));
        }
        self.option_u32(look.number_format.map(|id| id.0));
        self.option_u32(look.based_on.map(|id| id.0));
    }

    fn named_style(&mut self, style: &NamedStyle) {
        self.text(&style.name);
        self.u32(style.look.0);
        self.bool(style.removed);
    }
}

pub(super) const INFIXES: [Infix; 13] = [
    Infix::Power,
    Infix::Times,
    Infix::Divide,
    Infix::Add,
    Infix::Subtract,
    Infix::Join,
    Infix::Equal,
    Infix::NotEqual,
    Infix::Less,
    Infix::Greater,
    Infix::LessOrEqual,
    Infix::GreaterOrEqual,
    Infix::Range,
];
