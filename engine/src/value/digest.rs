//! R240: a Table's rows in their order as one 64-bit number, so a change of
//! order can tell the order it starts from without keeping the rows. It
//! covers what `same.rs` compares: each row's style and height, and each
//! cell's input, style and validation, everything inside it included. A
//! calculated cell counts as Empty, as it does in a record (R239).
//! Results are never in it (R33).
//!
//! The number is made and checked by the same engine, never saved in a file.

use std::hash::{Hash, Hasher};

use crate::fast_hash::FastMap;
use crate::formula::Formula;
use crate::object::Object;
use crate::slot::{Input, Slot};
use crate::table::{Table, TableRow};
use crate::value::{Literal, Value};

const SEED: u64 = 0x9E37_79B9_7F4A_7C15;

/// The digest of rows that stand in this order, from each row's own.
pub(crate) fn order_digest(rows: impl Iterator<Item = u64>) -> u64 {
    let mut mix = Mix(SEED);
    rows.for_each(|row| mix.write_u64(row));
    mix.finish()
}

/// Each row's digest, by position.
pub(crate) fn row_digests(table: &Table) -> Vec<u64> {
    let mut formulas = FastMap::default();
    let calculated = table.calculated_positions();
    let one = |row| {
        let mut digest = Digest {
            mix: Mix(SEED),
            formulas: &mut formulas,
        };
        digest.row(row, &calculated);
        digest.mix.finish()
    };
    table.stored_rows().map(one).collect()
}

/// Mixes words so that every bit of one reaches the whole number: a small
/// Number differs from another only in its top bits.
struct Mix(u64);

impl Hasher for Mix {
    fn write(&mut self, bytes: &[u8]) {
        let (chunks, rest) = bytes.as_chunks::<8>();
        for chunk in chunks {
            self.write_u64(u64::from_le_bytes(*chunk));
        }
        let mut word = [0u8; 8];
        word[..rest.len()].copy_from_slice(rest);
        self.write_u64(u64::from_le_bytes(word));
        self.write_u64(bytes.len() as u64);
    }
    fn write_u8(&mut self, n: u8) {
        self.write_u64(u64::from(n));
    }
    fn write_u32(&mut self, n: u32) {
        self.write_u64(u64::from(n));
    }
    fn write_usize(&mut self, n: usize) {
        self.write_u64(n as u64);
    }
    fn write_u64(&mut self, n: u64) {
        let mixed = (self.0 ^ n).wrapping_mul(SEED);
        self.0 = (mixed ^ (mixed >> 32)).wrapping_mul(SEED).rotate_left(23);
    }
    fn finish(&self) -> u64 {
        self.0
    }
}

struct Digest<'a> {
    mix: Mix,
    /// The digests of the trees met so far, by where each is stored: the
    /// rows of a filled field share one tree (R56). The Table outlives it,
    /// so no tree moves or goes.
    formulas: &'a mut FastMap<usize, u64>,
}

impl Digest<'_> {
    fn row(&mut self, row: &TableRow, calculated: &[usize]) {
        self.ids(row.style.map(|id| id.0), row.height);
        for (position, cell) in row.cells.iter().enumerate() {
            self.ids(cell.style.map(|id| id.0), cell.validation.map(|id| id.0));
            if calculated.contains(&position) {
                self.value(&Value::Empty);
            } else {
                self.input(&cell.input);
            }
        }
    }

    fn slot(&mut self, slot: &Slot) {
        self.ids(slot.style.map(|id| id.0), slot.validation.map(|id| id.0));
        self.input(&slot.input);
    }

    fn input(&mut self, input: &Input) {
        match input {
            Input::Value(value) => self.value(value),
            Input::Formula(formula) => {
                let tree = self.tree(formula);
                self.mix.write_u8(20);
                self.mix.write_u64(tree);
            }
            // Never stored.
            Input::Text(_) => self.mix.write_u8(21),
        }
    }

    /// Two optional ids in one word: 0 is none.
    fn ids(&mut self, a: Option<u32>, b: Option<u32>) {
        let word = |id: Option<u32>| id.map_or(0, |id| u64::from(id) + 1);
        self.mix.write_u64(word(a).rotate_left(32) ^ word(b));
    }

    fn tree(&mut self, formula: &Formula) -> u64 {
        let tree = formula.tree();
        *self
            .formulas
            .entry(std::ptr::from_ref(tree) as usize)
            .or_insert_with(|| {
                let (mut key, mut mix) = (Vec::new(), Mix(SEED));
                tree.key(&mut key);
                mix.write(&key);
                mix.finish()
            })
    }

    fn value(&mut self, value: &Value) {
        match value {
            Value::Empty => self.mix.write_u8(0),
            Value::Literal(Literal::Text(text)) => {
                self.mix.write_u8(1);
                self.mix.write(text.as_bytes());
            }
            Value::Literal(Literal::Boolean(boolean)) => {
                self.mix.write_u8(2);
                self.mix.write_u8(u8::from(*boolean));
            }
            Value::Literal(Literal::Number(n)) => self.number(3, *n),
            Value::Literal(Literal::Date(n)) => self.number(4, *n),
            Value::Literal(Literal::Time(n)) => self.number(5, *n),
            Value::Literal(Literal::DateTime(n)) => self.number(6, *n),
            Value::Literal(Literal::Duration(n)) => self.number(7, *n),
            Value::Error(error) => {
                self.mix.write_u8(8);
                self.mix.write(error.kind.model_name().as_bytes());
                error.origin.hash(&mut self.mix);
                error.addresses.hash(&mut self.mix);
            }
            Value::Object(object) => {
                self.mix.write_u8(9);
                self.object(object);
            }
            Value::List(list) => {
                self.mix.write_u8(10);
                self.mix.write_usize(list.len());
                list.iter().for_each(|slot| self.slot(slot));
            }
            Value::Array(array) => {
                self.mix.write_u8(11);
                for count in [array.rows(), array.columns(), array.filled()] {
                    self.mix.write_usize(count);
                }
                for (at, slot) in array.filled_cells() {
                    at.hash(&mut self.mix);
                    self.slot(slot);
                }
                for (line, style) in array.row_styles().chain(array.column_styles()) {
                    (line, style.0).hash(&mut self.mix);
                }
            }
            Value::Table(table) => {
                self.mix.write_u8(12);
                self.table(table);
            }
            // Neither is ever in a Table's cell (R20, R182).
            Value::Grid(_) | Value::Function(_) => self.mix.write_u8(13),
        }
    }

    fn number(&mut self, tag: u8, n: f64) {
        self.mix.write_u8(tag);
        self.mix.write_u64(n.to_bits());
    }

    fn object(&mut self, object: &Object) {
        self.mix.write_usize(object.len());
        for (key, slot) in object.entries() {
            self.mix.write(key.as_bytes());
            self.slot(slot);
        }
    }

    fn table(&mut self, table: &Table) {
        self.mix.write_usize(table.fields().len());
        for field in table.fields() {
            self.mix.write_u32(field.id.0);
            self.mix.write(field.name.as_bytes());
            table.field_style(field.id).map(|id| id.0).hash(&mut self.mix);
            table.field_width(field.id).hash(&mut self.mix);
            table.field_validation(field.id).map(|id| id.0).hash(&mut self.mix);
            if let Some(formula) = table.field_formula(field.id) {
                self.input(formula);
            }
        }
        self.mix.write_usize(table.filters().len());
        for filter in table.filters() {
            self.mix.write_u32(filter.field.0);
            self.mix.write_u8(filter.op.byte());
            self.value(&filter.value);
        }
        self.mix.write_usize(table.row_count());
        let calculated = table.calculated_positions();
        table.stored_rows().for_each(|row| self.row(row, &calculated));
    }
}
