//! R42, R80: after lines are deleted, inserted, undone and redone, every
//! result equals the result of the same document calculated from nothing, and
//! nothing reads stale. Only what a change can affect is worked out again, so
//! an old value left standing is what these tests look for.
//!
//! The formulas are the app's own functions, in three blocks:
//! ranges a delete cuts at the start, in the middle and at the end or takes
//! whole, whole columns and rows, spills and what reads them, Names, errors,
//! references picked while calculating (INDEX, CHOOSE), and functions that
//! look at a formula or a place (FORMULATEXT, ROW, ROWS).
//!
//! The marks for formulas that are worked out again whatever changed (NOW),
//! that look at a formula or a place, or that pick a reference while
//! calculating are compared too: they move with their cells. And the graph
//! holds one entry for each column a formula reads, none left behind.
//!
//! `DELETE_FUZZ=<documents>` sets the number of documents (default 60).

use crate::address::{Address, Reference, Step};
use crate::document::{BlockId, DATA, Document};
use crate::functions::Functions;
use crate::graph::{Filing, Rect, WIDE};
use crate::grid::Grid;
use crate::lines::Axis;
use crate::names::Named;
use crate::slot::Slot;
use crate::transaction::{Operation, Transaction};
use crate::value::Value;

use super::graph_fuzz::Random;

const ROWS: u64 = 14;
const COLUMNS: u64 = 7;
const BLOCKS: [&str; 3] = ["Sheet", "Other", "Third"];

struct Book {
    doc: Document,
    functions: Functions,
    blocks: Vec<BlockId>,
}

impl Book {
    fn new() -> Book {
        let functions = crate::shapes::shaped();
        let mut doc = Document::new();
        let blocks = BLOCKS
            .map(|name| {
                let block = doc.add_block();
                doc.set_block_name(block, name).unwrap();
                doc.set_property(block, DATA, Slot::new(Grid::new().into())).unwrap();
                block
            })
            .to_vec();
        doc.calc.context = Some(super::formula_clock::context(1));
        doc.recalc(&functions);
        Book { doc, functions, blocks }
    }

    fn cell(&mut self, block: usize, row: u64, column: u64) -> Address {
        let data = self.doc.keys.intern(DATA);
        Address::block(self.blocks[block])
            .then(Step::Key(data))
            .then(Step::Cell(row as u32, column as u32))
    }

    /// Applies one transaction; `None` when the engine refuses it.
    fn apply(&mut self, operations: Vec<Operation>) -> Option<crate::transaction::Applied> {
        self.doc.apply(Transaction::new(operations), &self.functions).ok()
    }

    /// Every result against the same document calculated from nothing.
    fn compare(&self, what: &dyn Fn() -> String) {
        // One entry in the graph for each column a formula reads, none left
        // behind by a formula taken out of where it wasn't.
        let graph = &self.doc.calc.graph;
        let entries = |reads: Vec<Filing>| -> usize {
            let columns = |rect: &Rect| rect.columns.1 - rect.columns.0;
            let count = |filing: &Filing| match filing {
                Filing::Name(_) => 0,
                Filing::Area(_, _, rect) if columns(rect) < WIDE => columns(rect) as usize + 1,
                _ => 1,
            };
            reads.iter().map(count).sum()
        };
        let alone = super::graph_fuzz::readers(&self.doc)
            .into_iter()
            .filter(|(who, _)| !graph.grouped(graph.id(who).unwrap()));
        let want: usize = alone.map(|(_, reads)| entries(reads)).sum();
        assert_eq!(graph.plain_entries(), want, "{}: entries in the graph", what());
        let mut fresh = self.doc.clone();
        fresh.invalidate();
        fresh.recalc(&self.functions);
        assert_eq!(self.doc.calc.volatile, fresh.calc.volatile, "{}: volatile", what());
        assert_eq!(
            self.doc.calc.inspecting,
            fresh.calc.inspecting,
            "{}: inspecting",
            what()
        );
        assert_eq!(self.doc.calc.dynamic, fresh.calc.dynamic, "{}: dynamic", what());
        let (formulas, _) = self.doc.readers_inside(None);
        for at in formulas {
            let (got, want) = match (self.doc.result(&at), fresh.result(&at)) {
                (Ok(got), Ok(want)) => (got, want),
                // Spills that never settle answer an open question (R84).
                (got, want) => {
                    let (got, want) = (got.map(|g| g.value), want.map(|w| w.value));
                    panic!("{}: {at:?} is {got:?}, from nothing {want:?}", what());
                }
            };
            assert!(!got.stale, "{}: {at:?} reads stale", what());
            assert!(
                crate::same::same_value(&got.value, &want.value),
                "{}: {at:?} is {:?}, from nothing {:?}",
                what(),
                got.value,
                want.value
            );
        }
    }
}

fn letter(column: u64) -> char {
    (b'A' + column as u8) as char
}

/// A formula of the kinds in the module's text, for a cell in `column` of
/// `block`. It reads the blocks before its own, and its own block's columns
/// to its left, which no line change turns round: so nothing reads itself.
/// (Cycles are in `graph_fuzz.rs`: the order of the cells their errors name
/// depends on the order of the edits.)
fn formula(random: &mut Random, block: usize, column: u64) -> String {
    let row = random.below(ROWS) + 1;
    let last = row + random.below(6);
    let from = random.below(block as u64 + 1) as usize;
    let (from, columns) = match (from == block, column) {
        (false, _) => (from, COLUMNS),
        (true, 0) if block == 0 => return format!("=SEQUENCE({})", random.below(4) + 1),
        (true, 0) => (block - 1, COLUMNS),
        (true, left) => (block, left),
    };
    let own = from == block;
    let first = random.below(columns);
    let (c, d) = (letter(first), letter((first + random.below(3)).min(columns - 1)));
    let place = if own {
        String::new()
    } else {
        format!("{}!", BLOCKS[from])
    };
    let one = format!("{place}{c}{row}");
    let area = format!("{place}{c}{row}:{d}{last}");
    match random.below(22) {
        // Whole rows of its own block, and the Name (in the first block),
        // would read the formula itself.
        6 if own => format!("=SUM({area})"),
        16 | 17 if block == 0 => format!("=MAX({area})"),
        0 | 1 => format!("={one}+1"),
        2..=4 => format!("=SUM({area})"),
        5 => format!("=SUM({place}{c}:{d})"),
        6 => format!("=SUM({place}{row}:{last})"),
        7 => format!("=SUM({place}${c}${row}:{d}{last})"),
        8 => format!("=SEQUENCE({})", random.below(4) + 1),
        9 => format!("=SEQUENCE({one})"),
        10 => format!("=SUM({one}#)"),
        11 => format!("=INDEX({area}, 1)"),
        12 => format!("=SUM(INDEX({area}, 1, 1), {one})"),
        13 => format!("=SUM(CHOOSE({}, {area}, {one}))", random.below(2) + 1),
        14 => format!("=FORMULATEXT({one})"),
        15 => format!("=ROW({one})+ROWS({area})"),
        16 => "=Rate*2".to_string(),
        17 => format!("=SUM(Rate, {area})"),
        18 => format!("={one}/0"),
        19 => format!("=SUM({place}{c}{row}:INDEX({area}, 1, 1))"),
        20 => format!("=IF({one}=0, NOW(), {one})"),
        _ => format!("=COUNT({area}, {one})"),
    }
}

/// How many deletes, undos and redos a run compared.
#[derive(Default)]
struct Seen {
    deletes: usize,
    undone: usize,
    redone: usize,
}

fn run(seed: u64, seen: &mut Seen) {
    let mut random = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let mut book = Book::new();
    let rate = book.cell(0, 2, 1);
    book.apply(vec![Operation::AddName {
        name: "Rate".into(),
        content: Named::Reference(Reference::new(rate)),
    }])
    .unwrap();
    // Numbers in two of three cells, formulas in the rest: one at a time, as
    // a cell may refuse one (a spill it can't have, text that isn't allowed).
    for block in 0..BLOCKS.len() {
        for row in 0..ROWS {
            for column in 0..COLUMNS {
                let at = book.cell(block, row, column);
                let _ = match random.below(6) {
                    0..=2 => book.apply(vec![Operation::SetValue {
                        at,
                        value: Value::number(random.below(9) as f64),
                    }]),
                    3 | 4 => book.apply(vec![Operation::SetFormula {
                        at,
                        text: formula(&mut random, block, column),
                    }]),
                    _ => None,
                };
            }
        }
    }
    book.compare(&|| format!("seed {seed}, filled"));
    let mut done = Vec::new();
    let mut undone = Vec::new();
    for step in 0..60 {
        let block = random.below(BLOCKS.len() as u64) as usize;
        let axis = if random.chance(60) { Axis::Rows } else { Axis::Columns };
        let lines = if axis == Axis::Rows { ROWS } else { COLUMNS };
        let (at, count) = (random.below(lines) as u32, random.below(4) as u32 + 1);
        let id = book.blocks[block];
        let kind = random.below(100);
        let operation = match kind {
            0..=39 => Operation::DeleteLines {
                block: id,
                axis,
                at,
                count,
            },
            40..=59 => Operation::InsertLines {
                block: id,
                axis,
                at,
                count,
            },
            60..=69 => {
                let (row, column) = (random.below(ROWS), random.below(COLUMNS));
                let at = book.cell(block, row, column);
                if random.chance(50) {
                    let text = formula(&mut random, block, column);
                    Operation::SetFormula { at, text }
                } else {
                    let value = Value::number(random.below(9) as f64);
                    Operation::SetValue { at, value }
                }
            }
            70..=87 => {
                if let Some(record) = done.pop() {
                    book.doc.undo(&record, &book.functions).unwrap();
                    undone.push(record);
                    seen.undone += 1;
                    book.compare(&|| format!("seed {seed} step {step}, undone"));
                }
                continue;
            }
            _ => {
                if let Some(record) = undone.pop() {
                    book.doc.redo(&record, &book.functions).unwrap();
                    done.push(record);
                    seen.redone += 1;
                    book.compare(&|| format!("seed {seed} step {step}, redone"));
                }
                continue;
            }
        };
        let said = format!("{operation:?}");
        if let Some(applied) = book.apply(vec![operation]) {
            seen.deletes += usize::from(kind < 40);
            done.push(applied.record);
            undone.clear();
            book.compare(&|| format!("seed {seed} step {step}, {said}"));
        }
    }
}

#[test]
fn r42_every_value_after_a_delete_is_what_a_full_calculation_gives() {
    let documents: u64 = std::env::var("DELETE_FUZZ")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(60);
    let mut seen = Seen::default();
    for seed in 1..=documents {
        run(seed, &mut seen);
    }
    if documents > 60 {
        eprintln!(
            "delete fuzz: {documents} documents, {} deletes, {} undos, {} redos, 0 mismatches",
            seen.deletes, seen.undone, seen.redone
        );
    }
    let least = documents as usize * 3;
    assert!(seen.deletes > least && seen.undone > least && seen.redone > documents as usize);
}
