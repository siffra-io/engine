//! The graph against a reference. Random edits to two Grids (values,
//! formulas in a few shapes, fills down and across with a step, clears,
//! cycles, whole columns and rows, reads from another block, line inserts
//! and deletes, undo), and to a Table with a calculated field that reads them
//! (R239): its formula set, changed and removed, rows added and deleted. After
//! each one:
//!
//! - the readers the graph gives for random cells and areas are exactly the
//!   readers a plain scan finds: every formula's references read again from
//!   scratch and tested against the cell (R45, R81);
//! - every few steps and after every line change, every result equals the result of a document built
//!   again from nothing and calculated in full, and nothing reads stale.
//!
//! `GRAPH_FUZZ=<steps>` sets the number of steps (default 4,000; the build
//! brief runs it at 100,000).

use std::collections::BTreeSet;

use crate::address::{Address, KeyId, Step};
use crate::document::{BlockId, DATA, Document};
use crate::graph::{Dependent, Filing, Lane, Rect};
use crate::lines::Axis;
use crate::object::Object;
use crate::read::Context;
use crate::slot::Slot;
use crate::table::{FieldId, Table};
use crate::transaction::{Operation, Transaction};
use crate::value::Value;

use super::recalc::{Sheet, functions};

pub(super) struct Random(pub(super) u64);

impl Random {
    pub(super) fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    pub(super) fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
    pub(super) fn chance(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }
}

pub(super) const ROWS: u64 = 40;
pub(super) const COLUMNS: u64 = 6;

fn letter(column: u64) -> char {
    (b'A' + column as u8) as char
}

/// A formula for the cell at (row, column), 0-based, in one of a few shapes.
/// `shape` and `offset` stay the same along a fill, so a fill reads in one
/// shape.
pub(super) fn formula(shape: u64, offset: i64, row: u64, column: u64, other: &str) -> String {
    let r = |d: i64| (row as i64 + 1 + d).clamp(1, ROWS as i64);
    let c = |d: i64| letter((column as i64 + d).clamp(0, COLUMNS as i64 - 1) as u64);
    match shape {
        0 => format!("={}{}+1", c(-1), r(offset)),
        1 => format!("=TESTSUM($A$1:A{})", r(0)),
        2 => format!("=TESTSUM(A{}:B{})", r(-1), r(1)),
        3 => format!("={}{}*2", c(0), r(-1)),
        4 => "=TESTSUM(C:C)".to_string(),
        5 => "=TESTSUM(3:3)".to_string(),
        6 => format!("={other}!A{}+1", r(offset)),
        7 => format!("=$B$2+{}{}", c(-1), r(0)),
        8 => format!("=TESTSUM(A{}:A{}, $C$1)", r(0), r(3)),
        9 => format!("={}{}", c(1), r(0)),
        10 => format!("={}{}", c(-1), r(0)),
        _ => format!("=TESTSUM({}{}:{}{})", c(-2), r(offset), c(-1), r(offset + 2)),
    }
}

/// Whether a reader filed under `filing` reads what changed at `probe`
/// (R45, R81), worked out from the rule alone.
fn touches(filing: &Filing, probe: &Address) -> bool {
    match filing {
        Filing::Whole(at) => at.covers(probe) || probe.covers(at),
        Filing::Area(container, lane, rect) => {
            if probe.covers(container) {
                return true;
            }
            if !container.covers(probe) {
                return false;
            }
            // A position only meets a read of its own kind.
            match (lane, probe.path.get(container.path.len())) {
                (Lane::Cell, Some(Step::Cell(row, column))) | (Lane::Element, Some(Step::Element(row, column))) => {
                    rect.contains(*row, *column)
                }
                (Lane::Item, Some(Step::Item(item))) => rect.contains(*item, 0),
                (Lane::Field, Some(Step::Field(field, row))) => rect.contains(*row, field.0),
                _ => false,
            }
        }
        Filing::Name(_) => false,
    }
}

/// Every reader with what it reads, from scratch.
pub(super) fn readers(doc: &Document) -> Vec<(Dependent, Vec<Filing>)> {
    let (formulas, _) = doc.readers_inside(None);
    formulas
        .into_iter()
        .filter_map(|at| {
            let formula = doc.formula_at(&at)?;
            let filings = doc.filings(formula.tree(), Context::of(&at));
            Some((Dependent::Formula(at), filings))
        })
        .collect()
}

pub(super) struct World {
    pub(super) sheet: BlockId,
    pub(super) other: BlockId,
    pub(super) data: crate::address::KeyId,
}

impl World {
    fn cell(&self, block: BlockId, row: u64, column: u64) -> Address {
        Address::block(block)
            .then(Step::Key(self.data))
            .then(Step::Cell(row as u32, column as u32))
    }
}

pub(super) fn check(doc: &Document, world: &World, random: &mut Random, step: u64, seed: u64) {
    let all = readers(doc);
    for _ in 0..3 {
        let block = if random.chance(80) { world.sheet } else { world.other };
        let probe = world.cell(block, random.below(ROWS + 2), random.below(COLUMNS + 1));
        let got = doc.dependents(&probe);
        let want: BTreeSet<Dependent> = all
            .iter()
            .filter(|(_, filings)| filings.iter().any(|f| touches(f, &probe)))
            .map(|(who, _)| who.clone())
            .collect();
        assert_eq!(got, want, "seed {seed} step {step}: readers of {probe:?}");
    }
    let grid = Address::block(world.sheet).then(Step::Key(world.data));
    let (r, c) = (random.below(ROWS) as u32, random.below(COLUMNS) as u32);
    let area = Rect {
        rows: (r, r + random.below(4) as u32),
        columns: (c, c + random.below(3) as u32),
    };
    let mut ids = Vec::new();
    doc.calc.graph.dependents_in_area(&grid, &area, &mut ids);
    let got: BTreeSet<Dependent> = ids
        .into_iter()
        .filter_map(|id| doc.calc.graph.who(id).cloned())
        .collect();
    let want: BTreeSet<Dependent> = all
        .iter()
        .filter(|(_, filings)| {
            filings.iter().any(
                |f| matches!(f, Filing::Area(container, Lane::Cell, rect) if *container == grid && rect.meets(&area)),
            )
        })
        .map(|(who, _)| who.clone())
        .collect();
    assert_eq!(got, want, "seed {seed} step {step}: readers of {area:?}");
}

pub(super) fn compare_results(doc: &Document, seed: u64, step: u64) {
    let functions = functions();
    let mut fresh = doc.clone();
    fresh.invalidate();
    fresh.recalc(&functions);
    let (formulas, _) = doc.readers_inside(None);
    for at in formulas {
        let got = doc.result(&at).unwrap();
        let want = fresh.result(&at).unwrap();
        assert!(!got.stale, "seed {seed} step {step}: {at:?} reads stale");
        assert!(
            crate::same::same_value(&got.value, &want.value),
            "seed {seed} step {step}: {at:?} is {:?}, built afresh {:?}",
            got.value,
            want.value
        );
    }
}

/// One change to the Table at `table`: its field Total's formula set or
/// removed, rows added or deleted, or a Qty set (R239).
fn table_operation(
    random: &mut Random,
    doc: &Document,
    table: &Address,
    (opening, entries): (KeyId, [KeyId; 2]),
) -> Operation {
    let rows = match doc.peek(table).as_ref().and_then(Slot::value) {
        Some(Value::Table(now)) => now.row_count() as u64,
        _ => 0,
    };
    let table = table.clone();
    match random.below(12) {
        // R241: running totals, and what the rows below hold.
        8 | 9 => {
            let by = random.below(3) + 1;
            Operation::SetFieldFormula {
                table,
                field: FieldId(1),
                text: Some(match random.below(5) {
                    0 | 1 => "=PREVIOUS([@Total])+[@Qty]".to_string(),
                    2 => format!("=PREVIOUS([@Qty], {by})+NEXT([@Qty], {by})"),
                    3 => format!("=TESTSUM(NEXT([@Qty], {by}), PREVIOUS([@Total]), Sheet!A{by})"),
                    _ => "=NEXT([@Total])+[@Qty]".to_string(),
                }),
            }
        }
        // R242: the opening row, one entry at a time or whole.
        10 | 11 => {
            let row = Address {
                root: table.root,
                path: vec![Step::Key(opening)],
            };
            let entry = row.clone().then(Step::Key(entries[random.below(2) as usize]));
            let there = doc.peek(&row).is_some();
            match random.below(6) {
                0 => Operation::RemoveProperty { at: row },
                1 if there => Operation::RemoveProperty { at: entry },
                2 | 3 if there => Operation::SetFormula {
                    at: entry,
                    text: format!("=Sheet!A{}+1", random.below(ROWS) + 1),
                },
                4 if there => Operation::SetProperty {
                    at: entry,
                    slot: Slot::new(Value::number(random.below(90) as f64)),
                },
                _ => {
                    let mut entries = Object::new();
                    for name in ["f0", "f1"] {
                        if random.chance(70) {
                            entries
                                .set(name, Slot::new(Value::number(random.below(90) as f64)))
                                .unwrap();
                        }
                    }
                    Operation::SetProperty {
                        at: row,
                        slot: Slot::new(entries.into()),
                    }
                }
            }
        }
        0..=2 => {
            let (row, column) = (random.below(ROWS) + 1, letter(random.below(COLUMNS)));
            Operation::SetFieldFormula {
                table,
                field: FieldId(1),
                text: Some(match random.below(5) {
                    0 => format!("=[@Qty]*Sheet!{column}{row}"),
                    1 => format!("=TESTSUM(Sheet!A{row}:B{})", row + 2),
                    2 => format!("=Other!$A${row}+[@Qty]"),
                    3 => format!("=TESTSUM(Sheet!{column}:{column})"),
                    _ => "=TESTSUM(Orders[Qty])".to_string(),
                }),
            }
        }
        3 => Operation::SetFieldFormula {
            table,
            field: FieldId(1),
            text: None,
        },
        4 | 5 => Operation::InsertRows {
            table,
            at: random.below(rows + 1) as usize,
            rows: vec![vec![Slot::new(Value::number(random.below(9) as f64)), Slot::empty()]],
        },
        6 if random.chance(50) => Operation::SortRows {
            table,
            field: FieldId(0),
            descending: random.chance(50),
        },
        6 => Operation::DeleteRows {
            table,
            at: random.below(rows + 1) as usize,
            count: random.below(rows + 1).max(1) as usize,
        },
        _ => Operation::SetValue {
            at: table.then(Step::Field(FieldId(0), random.below(rows) as u32)),
            value: Value::number(random.below(9) as f64),
        },
    }
}

/// Answers how many transactions touched the Table (R239).
fn run(seed: u64, steps: u64) -> u64 {
    let mut random = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let mut s = Sheet::new();
    let other = s.doc.add_block();
    s.doc.set_block_name(other, "Other").unwrap();
    s.doc
        .set_property(other, DATA, Slot::new(crate::grid::Grid::new().into()))
        .unwrap();
    let world = World {
        sheet: s.sheet,
        other,
        data: s.doc.keys.intern(DATA),
    };
    let orders = s.doc.add_block();
    s.doc.set_block_name(orders, "Orders").unwrap();
    s.doc
        .set_property(orders, DATA, Slot::new(Table::new(&["Qty", "Total"]).unwrap().into()))
        .unwrap();
    let table = Address::block(orders).then(Step::Key(world.data));
    let keys = &mut s.doc.keys;
    let keys = (keys.intern("_opening"), [keys.intern("f0"), keys.intern("f1")]);
    let mut calculated = 0;
    s.recalc();
    let mut records = Vec::new();
    let mut moved = 0;
    for step in 0..steps {
        let block = if random.chance(85) { world.sheet } else { world.other };
        let (row, column) = (random.below(ROWS), random.below(COLUMNS));
        let kind = random.below(110);
        let mut operations = Vec::new();
        let mut lines = false;
        if kind >= 100 {
            operations.push(table_operation(&mut random, &s.doc, &table, keys));
        } else if kind < 25 {
            operations.push(Operation::SetValue {
                at: world.cell(block, row, column),
                value: Value::number(random.below(9) as f64),
            });
        } else if kind < 55 {
            let text = formula(random.below(12), random.below(5) as i64 - 2, row, column, "Other");
            operations.push(Operation::SetFormula {
                at: world.cell(block, row, column),
                text,
            });
        } else if kind < 75 {
            // A fill: down or across, with a step.
            let (shape, offset) = (random.below(12), random.below(5) as i64 - 2);
            let (down, step_by, length) = (random.chance(70), random.below(3) + 1, random.below(9) + 2);
            for k in 0..length {
                let (r, c) = if down {
                    (row + k * step_by, column)
                } else {
                    (row, column + k * step_by)
                };
                if r >= ROWS || c >= COLUMNS {
                    break;
                }
                operations.push(Operation::SetFormula {
                    at: world.cell(block, r, c),
                    text: formula(shape, offset, r, c, "Other"),
                });
            }
        } else if kind < 84 {
            operations.push(Operation::SetValue {
                at: world.cell(block, row, column),
                value: Value::Empty,
            });
        } else if kind < 93 {
            // Lines inserted or deleted (R42).
            let axis = if random.chance(65) { Axis::Rows } else { Axis::Columns };
            let at = if axis == Axis::Rows { row } else { column } as u32;
            let count = random.below(2) as u32 + 1;
            operations.push(if random.chance(50) {
                Operation::InsertLines { block, axis, at, count }
            } else {
                Operation::DeleteLines { block, axis, at, count }
            });
            lines = true;
        } else if let Some(record) = records.pop() {
            s.doc.undo(&record, &s.functions).unwrap();
        }
        if !operations.is_empty()
            && let Ok(applied) = s.doc.apply(Transaction::new(operations), &s.functions)
        {
            moved += usize::from(lines);
            calculated += u64::from(kind >= 100);
            records.push(applied.record);
            if records.len() > 20 {
                records.remove(0);
            }
        }
        check(&s.doc, &world, &mut random, step, seed);
        if std::env::var_os("GRAPH_FUZZ_SHOW").is_some() && step % 100 == 0 {
            eprintln!(
                "{:?} cycles {}",
                s.doc.calc.graph.summary(),
                s.doc.calc.marks.cycles.iter().filter(|c| !c.is_empty()).count()
            );
        }
        if lines || kind >= 100 || step % 10 == 9 {
            compare_results(&s.doc, seed, step);
        }
    }
    assert!(steps < 100 || moved > 0, "seed {seed}: no line change went through");
    calculated
}

#[test]
fn the_graph_matches_a_plain_scan_and_a_full_rebuild() {
    let total: u64 = std::env::var("GRAPH_FUZZ")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(4_000);
    let per = 500;
    let calculated: u64 = (0..total.div_ceil(per))
        .map(|seed| run(seed + 1, per.min(total - seed * per)))
        .sum();
    if total > 4_000 {
        eprintln!("graph fuzz: {total} steps, {calculated} transactions touching a calculated field, 0 mismatches");
    }
    assert!(
        calculated * 50 > total,
        "too few touched a calculated field: {calculated}"
    );
}

/// Redoing a row insert keeps a moved formula in the graph: a formula that
/// moved reads the same cells afterwards (it used to be filed at its old
/// place with its new text, and read nothing).
#[test]
fn a_redone_row_insert_keeps_the_moved_formula_filed() {
    let mut sheet = Sheet::new();
    let data = sheet.doc.keys.intern(DATA);
    let cell = |r: u32, c: u32| Address::block(sheet.sheet).then(Step::Key(data)).then(Step::Cell(r, c));
    let set = vec![Operation::SetFormula {
        at: cell(21, 4),
        text: "=TESTSUM(3:3)".into(),
    }];
    sheet.doc.apply(Transaction::new(set), &sheet.functions).unwrap();
    sheet.doc.recalc(&sheet.functions);
    let insert = vec![Operation::InsertLines {
        block: sheet.sheet,
        axis: Axis::Rows,
        at: 8,
        count: 3,
    }];
    let done = sheet.doc.apply(Transaction::new(insert), &sheet.functions).unwrap();
    let moved = BTreeSet::from([Dependent::Formula(cell(24, 4))]);
    assert_eq!(sheet.doc.dependents(&cell(2, 0)), moved);
    sheet.doc.undo(&done.record, &sheet.functions).unwrap();
    sheet.doc.recalc(&sheet.functions);
    assert_eq!(
        sheet.doc.dependents(&cell(2, 0)),
        BTreeSet::from([Dependent::Formula(cell(21, 4))])
    );
    sheet.doc.redo(&done.record, &sheet.functions).unwrap();
    sheet.doc.recalc(&sheet.functions);
    assert_eq!(sheet.doc.dependents(&cell(2, 0)), moved);
}
