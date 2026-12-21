//! R196: Grid cells in `CELS`, in lanes, and the Grid formulas in `FMLA`.
//! A formula filled across many cells is one tree (R56): it is written once,
//! as its text in the first cell where that text reads back as the same
//! tree, and every cell sharing the tree points at that entry.

use std::collections::HashMap;

use crate::address::Root;
use crate::document::{BlockId, DATA, Document};
use crate::error::EngineError;
use crate::file::bytes::{FileReader, FileWriter, damaged};
use crate::file::refs::{position, read_position};
use crate::file::values_in::Reader;
use crate::file::values_out::Writer;
use crate::formula::{Coord, Extent, Node, RangePart, RefStep};
use crate::grid::Grid;
use crate::limits::{GRID_COLUMNS, GRID_ROWS};
use crate::slot::{Input, Slot, StyleId, ValidationId};
use crate::value::{Literal, Value};

/// How much one `CELS` section holds before a new one starts (R194).
const SECTION: usize = 64 * 1024;

// Cell kinds (R196), in a kind byte's low five bits.
const K_EMPTY: u8 = 0;
const K_NUMBER: u8 = 1;
const K_TRUE: u8 = 2;
const K_FALSE: u8 = 3;
const K_TEXT: u8 = 4;
const K_DATE: u8 = 5;
const K_TIME: u8 = 6;
const K_DATETIME: u8 = 7;
const K_DURATION: u8 = 8;
pub(crate) const K_FORMULA: u8 = 9;
const K_OTHER: u8 = 10;
const K_DECIMAL: u8 = 16;
/// R198: a formula cell with no saved result.
pub(crate) const K_NONE: u8 = 31;
const KIND: u8 = 0x1f;
const HAS_STYLE: u8 = 0x20;
const HAS_VALIDATION: u8 = 0x40;

const POW10: [f64; 10] = [1.0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9];

/// A number as a whole count of tenths, hundredths and so on, when that is
/// exact: the scale and the digits.
fn decimal(n: f64) -> Option<(u8, i64)> {
    if !n.is_finite() || (n == 0.0 && n.is_sign_negative()) {
        return None;
    }
    for (scale, &p) in POW10.iter().enumerate() {
        let m = (n * p).round();
        if m.abs() < 9.0e15 && m / p == n {
            return Some((scale as u8, m as i64));
        }
    }
    None
}

/// The lanes of one section (R196).
#[derive(Default)]
pub(crate) struct Lanes {
    pub(crate) shape: FileWriter,
    rows: FileWriter,
    kinds: FileWriter,
    ints: FileWriter,
    floats: FileWriter,
    texts: FileWriter,
    formulas: FileWriter,
    styles: FileWriter,
    validations: FileWriter,
    others: FileWriter,
    last_formula: i64,
    pub(crate) blocks: usize,
}

impl Lanes {
    fn size(&self) -> usize {
        self.all().iter().map(|lane| lane.bytes.len()).sum()
    }

    fn all(&self) -> [&FileWriter; 10] {
        [
            &self.shape,
            &self.rows,
            &self.kinds,
            &self.ints,
            &self.floats,
            &self.texts,
            &self.formulas,
            &self.styles,
            &self.validations,
            &self.others,
        ]
    }

    pub(crate) fn finish(&self) -> Vec<u8> {
        let mut out = FileWriter::default();
        out.count(self.blocks);
        for lane in self.all() {
            out.count(lane.bytes.len());
        }
        for lane in self.all() {
            out.raw(&lane.bytes);
        }
        out.bytes
    }

    /// A value in the lanes: its kind byte, without record bits, and its
    /// payload. Anything the lanes don't hold goes to others as a slot.
    pub(crate) fn value(&mut self, w: &mut Writer<'_>, value: &Value) -> u8 {
        let float = |lanes: &mut Lanes, kind: u8, n: f64| {
            lanes.floats.f64(n);
            kind
        };
        match value {
            Value::Empty => K_EMPTY,
            Value::Literal(Literal::Number(n)) => match decimal(*n) {
                Some((scale, m)) => {
                    self.ints.signed(m);
                    K_DECIMAL + scale
                }
                None => float(self, K_NUMBER, *n),
            },
            Value::Literal(Literal::Boolean(true)) => K_TRUE,
            Value::Literal(Literal::Boolean(false)) => K_FALSE,
            Value::Literal(Literal::Text(text)) => {
                w.texts.text(&mut self.texts, text);
                K_TEXT
            }
            Value::Literal(Literal::Date(n)) => float(self, K_DATE, *n),
            Value::Literal(Literal::Time(n)) => float(self, K_TIME, *n),
            Value::Literal(Literal::DateTime(n)) => float(self, K_DATETIME, *n),
            Value::Literal(Literal::Duration(n)) => float(self, K_DURATION, *n),
            other => {
                w.value(&mut self.others, other);
                K_OTHER
            }
        }
    }

    fn cell(&mut self, w: &mut Writer<'_>, slot: &Slot, formula: Option<u32>) {
        let mut kind = match (&slot.input, formula) {
            (_, Some(index)) => {
                let index = i64::from(index);
                self.formulas.signed(index - self.last_formula);
                self.last_formula = index;
                K_FORMULA
            }
            (Input::Value(value), None) => self.value(w, value),
            (Input::Formula(_) | Input::Text(_), None) => K_EMPTY,
        };
        if let Some(style) = slot.style {
            kind |= HAS_STYLE;
            self.styles.var(style.0.into());
        }
        if let Some(validation) = slot.validation {
            kind |= HAS_VALIDATION;
            self.validations.var(validation.0.into());
        }
        self.kinds.u8(kind);
    }
}

/// Whether a tree's grid references all land on the Grid from this cell,
/// with each range's ends in order: then its text written here reads back
/// as the same tree.
fn fits_here(tree: &Node, (row, column): (u32, u32)) -> bool {
    let fits = |coord: Coord, origin: u32, limit: u32| coord.resolve(origin, limit);
    let lines = |extent: Extent, origin: u32, limit: u32| match extent {
        Extent::Whole => true,
        Extent::Lines(a, b) => matches!((fits(a, origin, limit), fits(b, origin, limit)), (Some(a), Some(b)) if a <= b),
    };
    tree.references().iter().all(|reference| {
        let cells_fit = reference.path.iter().all(|step| match step {
            RefStep::Cell(cell) => {
                fits(cell.row, row, GRID_ROWS).is_some() && fits(cell.column, column, GRID_COLUMNS).is_some()
            }
            _ => true,
        });
        let range_fits = match reference.range {
            Some(RangePart::Cells { rows, columns }) => {
                lines(rows, row, GRID_ROWS) && lines(columns, column, GRID_COLUMNS)
            }
            _ => true,
        };
        cells_fit && range_fits
    })
}

/// The cells of every block's Grid, the `FMLA` entries, and the formula
/// cells in the order the sections list them (for `RSLT`).
pub(crate) struct Written {
    pub(crate) sections: Vec<Vec<u8>>,
    pub(crate) formulas: Vec<u8>,
    pub(crate) formula_cells: Vec<(BlockId, u32, u32)>,
}

pub(crate) fn write(doc: &Document, w: &mut Writer<'_>) -> Written {
    let mut entries: Vec<(String, u32, u32)> = Vec::new();
    // Entries by text: a tree whose text reads the same at an entry's cell
    // shares that entry, so two trees that print alike are written once and
    // a document saves as the one it opens to.
    let mut by_text: HashMap<String, Vec<u32>> = HashMap::new();
    let mut sections = Vec::new();
    let mut formula_cells = Vec::new();
    let mut lanes = Lanes::default();
    for (id, block) in doc.blocks() {
        let Some(Value::Grid(grid)) = block.get(DATA).and_then(Slot::value) else {
            continue;
        };
        w.own = Some(Root::Block(id));
        // Trees by content, as the document's tree store keeps them (R56):
        // two trees alike are one, as they are once opened.
        let mut groups: HashMap<*const Node, u32> = HashMap::new();
        let mut contents: HashMap<Vec<u8>, u32> = HashMap::new();
        let mut group_of = |tree: &Node| -> u32 {
            *groups.entry(std::ptr::from_ref(tree)).or_insert_with(|| {
                let mut key = Vec::new();
                tree.saved_key(&mut key);
                let next = contents.len() as u32;
                *contents.entry(key).or_insert(next)
            })
        };
        // The first cell where each tree fits, so its text there reads back.
        let mut anchors: HashMap<u32, (u32, u32)> = HashMap::new();
        for ((row, column), slot) in grid.cells() {
            if let Input::Formula(formula) = &slot.input {
                let group = group_of(formula.tree());
                if !anchors.contains_key(&group) && fits_here(formula.tree(), (row, column)) {
                    anchors.insert(group, (row, column));
                }
            }
        }
        let mut shared: HashMap<u32, u32> = HashMap::new();
        lanes.blocks += 1;
        lanes.shape.var(id.0);
        let columns = column_runs(grid);
        lanes.shape.count(columns.len());
        for (column, count) in &columns {
            position(&mut lanes.shape, *column);
            lanes.shape.count(*count);
        }
        let mut last: Option<(u32, u32)> = None;
        for ((row, column), slot) in grid.cells() {
            let gap = match last {
                Some((last_row, last_column)) if last_column == column => row - last_row - 1,
                _ => row,
            };
            lanes.rows.var(gap.into());
            last = Some((row, column));
            let index = match &slot.input {
                Input::Formula(formula) => {
                    let tree = group_of(formula.tree());
                    let index = match (shared.get(&tree), anchors.get(&tree)) {
                        (Some(&index), _) => index,
                        (None, anchor) => {
                            let at = anchor.copied().unwrap_or((row, column));
                            let text = w.formula_text(formula.tree(), at);
                            let same = by_text.get(&text).and_then(|indexes| {
                                indexes.iter().copied().find(|&index| {
                                    let (_, entry_row, entry_column) = &entries[index as usize];
                                    let there = (*entry_row, *entry_column);
                                    there == at || w.formula_text(formula.tree(), there) == text
                                })
                            });
                            let index = match same {
                                Some(index) => index,
                                None => {
                                    let index = entries.len() as u32;
                                    by_text.entry(text.clone()).or_default().push(index);
                                    entries.push((text, at.0, at.1));
                                    index
                                }
                            };
                            if anchor.is_some() {
                                shared.insert(tree, index);
                            }
                            index
                        }
                    };
                    formula_cells.push((id, row, column));
                    Some(index)
                }
                _ => None,
            };
            lanes.cell(w, slot, index);
        }
        if lanes.size() >= SECTION {
            sections.push(std::mem::take(&mut lanes).finish());
        }
    }
    if lanes.blocks > 0 {
        sections.push(lanes.finish());
    }
    let mut out = FileWriter::default();
    out.count(entries.len());
    for (text, row, column) in &entries {
        out.blob(text.as_bytes());
        position(&mut out, *row);
        position(&mut out, *column);
    }
    Written {
        sections,
        formulas: out.bytes,
        formula_cells,
    }
}

/// Each filled column and how many cells it has, in order.
fn column_runs(grid: &Grid) -> Vec<(u32, usize)> {
    let mut runs: Vec<(u32, usize)> = Vec::new();
    for ((_, column), _) in grid.cells() {
        match runs.last_mut() {
            Some((last, count)) if *last == column => *count += 1,
            _ => runs.push((column, 1)),
        }
    }
    runs
}

/// One cell as read: a slot, or a formula by its `FMLA` entry with its
/// record.
#[derive(Debug)]
pub(crate) enum CellIn {
    Slot(Slot),
    Formula(u32, Option<StyleId>, Option<ValidationId>),
}

/// The lanes of one section, being read.
pub(crate) struct LanesIn<'a> {
    pub(crate) shape: FileReader<'a>,
    rows: FileReader<'a>,
    kinds: FileReader<'a>,
    ints: FileReader<'a>,
    floats: FileReader<'a>,
    texts: FileReader<'a>,
    formulas: FileReader<'a>,
    styles: FileReader<'a>,
    validations: FileReader<'a>,
    others: FileReader<'a>,
    last_formula: i64,
    pub(crate) blocks: usize,
}

impl<'a> LanesIn<'a> {
    pub(crate) fn new(raw: &'a [u8]) -> Result<LanesIn<'a>, EngineError> {
        let mut r = FileReader::new(raw);
        let blocks = r.count()?;
        let mut lengths = [0usize; 10];
        for length in &mut lengths {
            *length = r.count()?;
        }
        let mut lanes = lengths.iter().map(|&n| r.take(n).map(FileReader::new));
        let mut next = || lanes.next().unwrap_or_else(damaged);
        let read = LanesIn {
            shape: next()?,
            rows: next()?,
            kinds: next()?,
            ints: next()?,
            floats: next()?,
            texts: next()?,
            formulas: next()?,
            styles: next()?,
            validations: next()?,
            others: next()?,
            last_formula: 0,
            blocks,
        };
        r.end()?;
        Ok(read)
    }

    /// Every lane read to its end: anything left over is damage.
    pub(crate) fn end(&self) -> Result<(), EngineError> {
        for lane in [
            &self.shape,
            &self.rows,
            &self.kinds,
            &self.ints,
            &self.floats,
            &self.texts,
            &self.formulas,
            &self.styles,
            &self.validations,
            &self.others,
        ] {
            lane.end()?;
        }
        Ok(())
    }

    /// The next kind byte.
    pub(crate) fn kind(&mut self) -> Result<u8, EngineError> {
        self.kinds.u8()
    }

    /// A value of a kind without record bits (R196).
    pub(crate) fn value(&mut self, kind: u8, reader: &mut Reader<'_, '_>) -> Result<Value, EngineError> {
        let float = |lanes: &mut LanesIn<'_>| -> Result<f64, EngineError> {
            let n = lanes.floats.f64()?;
            if n.is_finite() {
                Ok(if n == 0.0 { 0.0 } else { n })
            } else {
                damaged()
            }
        };
        Ok(match kind {
            K_EMPTY => Value::Empty,
            K_NUMBER => Value::number(float(self)?),
            K_TRUE => Value::boolean(true),
            K_FALSE => Value::boolean(false),
            K_TEXT => Value::text(reader.texts.text(&mut self.texts)?),
            K_DATE => Value::Literal(Literal::Date(float(self)?)),
            K_TIME => Value::Literal(Literal::Time(float(self)?)),
            K_DATETIME => Value::Literal(Literal::DateTime(float(self)?)),
            K_DURATION => Value::Literal(Literal::Duration(float(self)?)),
            K_OTHER => reader.value(&mut self.others)?,
            k @ K_DECIMAL..=25 => {
                let m = self.ints.signed()? as f64;
                let scale = usize::from(k - K_DECIMAL);
                Value::number(if scale == 0 { m } else { m / POW10[scale] })
            }
            _ => return damaged(),
        })
    }

    pub(crate) fn cell(&mut self, reader: &mut Reader<'_, '_>) -> Result<CellIn, EngineError> {
        let byte = self.kind()?;
        if byte & 0x80 != 0 {
            return damaged();
        }
        let kind = byte & KIND;
        let cell = if kind == K_FORMULA {
            self.last_formula += self.formulas.signed()?;
            let index = u32::try_from(self.last_formula).map_err(|_| EngineError::DamagedFile)?;
            CellIn::Formula(index, None, None)
        } else {
            CellIn::Slot(Slot::new(self.value(kind, reader)?))
        };
        let style = if byte & HAS_STYLE != 0 {
            Some(StyleId(self.styles.u32()?)).filter(|id| id.0 != 0)
        } else {
            None
        };
        let validation = if byte & HAS_VALIDATION != 0 {
            Some(ValidationId(self.validations.u32()?)).filter(|id| id.0 != 0)
        } else {
            None
        };
        Ok(match cell {
            CellIn::Formula(index, ..) => CellIn::Formula(index, style, validation),
            CellIn::Slot(mut slot) => {
                slot.style = style;
                slot.validation = validation;
                CellIn::Slot(slot)
            }
        })
    }

    /// One row gap, then the row it lands on.
    pub(crate) fn row(&mut self, after: Option<u32>) -> Result<u32, EngineError> {
        let gap = self.rows.u32()?;
        let row = match after {
            Some(last) => last.checked_add(1).and_then(|r| r.checked_add(gap)),
            None => Some(gap),
        };
        row.filter(|&row| row < GRID_ROWS).ok_or(EngineError::DamagedFile)
    }

    pub(crate) fn column(&mut self) -> Result<u32, EngineError> {
        read_position(&mut self.shape).and_then(|c| if c < GRID_COLUMNS { Ok(c) } else { damaged() })
    }
}

/// The `FMLA` entries: text, then the cell it is written for.
pub(crate) fn read_formulas(raw: &[u8]) -> Result<Vec<(String, u32, u32)>, EngineError> {
    let mut r = FileReader::new(raw);
    let n = r.count()?;
    let mut entries = Vec::with_capacity(n);
    for _ in 0..n {
        let text = r.text()?.to_string();
        let row = read_position(&mut r)?;
        let column = read_position(&mut r)?;
        entries.push((text, row, column));
    }
    r.end()?;
    Ok(entries)
}

/// Every Grid formula cell, blocks by id, then columns, then rows: the
/// order `CELS` lists them and `RSLT` follows (R198).
pub(crate) fn formula_cells(doc: &Document) -> Vec<(BlockId, u32, u32)> {
    let mut cells = Vec::new();
    for (id, block) in doc.blocks() {
        if let Some(Value::Grid(grid)) = block.get(DATA).and_then(Slot::value) {
            for ((row, column), slot) in grid.cells() {
                if matches!(slot.input, Input::Formula(_)) {
                    cells.push((id, row, column));
                }
            }
        }
    }
    cells
}
