//! Ordering with stand-ins (`calc_order.rs`): a group's fixed range, or a
//! whole value it reads, is one stand-in while ordering, between the cells
//! it holds and the members that read it. Random edits to the same two
//! documents, one ordered with stand-ins and one without: after each, every
//! formula has the same level and the same cycle, and every result is the
//! same. Runs go in slices, are cancelled by edits, and include formulas
//! that only inspect what they read (R148).
//!
//! `ORDER_FUZZ=<steps>` sets the number of steps (default 2,000).

use std::collections::BTreeMap;

use crate::address::{Address, Step};
use crate::document::{BlockId, DATA};
use crate::graph::Dependent;
use crate::lines::Axis;
use crate::slot::Slot;
use crate::transaction::{Operation, Transaction};
use crate::value::Value;

use super::graph_fuzz::{COLUMNS, ROWS, Random, formula};
use super::recalc::Sheet;

/// A formula in one of graph_fuzz's shapes, or one that reads a fixed range
/// (its own column's, so fills down meet themselves) or only inspects one.
fn text(random: &mut Random, shape: u64, offset: i64, row: u64, column: u64) -> String {
    match shape {
        12 => "=TESTSUM($A$1:$A$12)".into(),
        13 => "=TESTISFORMULA($B$1:$B$20)".into(),
        14 => "=TESTSUM($D:$D)+TESTISREF($A$3)".into(),
        15 => format!("=TESTSUM($B${}:$C${})", random.below(4) + 1, random.below(8) + 5),
        _ => formula(shape, offset, row, column, "Other"),
    }
}

/// Every formula's level and cycle, by address.
fn order(sheet: &Sheet) -> BTreeMap<Address, (u32, Vec<Address>)> {
    let graph = &sheet.doc.calc.graph;
    let marks = &sheet.doc.calc.marks;
    let mut out = BTreeMap::new();
    for id in 0..graph.capacity() as u32 {
        let Some(Dependent::Formula(at)) = graph.who(id) else {
            continue;
        };
        let mut cycle: Vec<Address> = marks
            .cycle_of(id)
            .unwrap_or_default()
            .iter()
            .filter_map(|&m| graph.who(m).map(|who| who.address().clone()))
            .collect();
        cycle.sort();
        out.insert(at.clone(), (marks.level[id as usize], cycle));
    }
    out
}

struct Pair {
    on: Sheet,
    off: Sheet,
    other: BlockId,
}

impl Pair {
    fn new() -> Pair {
        let make = |off: bool| {
            let mut s = Sheet::new();
            s.doc.calc.no_stand_ins = off;
            s.doc.keys.intern(DATA);
            let other = s.doc.add_block();
            s.doc.set_block_name(other, "Other").unwrap();
            s.doc
                .set_property(other, DATA, Slot::new(crate::grid::Grid::new().into()))
                .unwrap();
            s.recalc();
            (s, other)
        };
        let ((on, other), (off, _)) = (make(false), make(true));
        Pair { on, off, other }
    }

    fn cell(&mut self, block: BlockId, row: u64, column: u64) -> Address {
        let data = self.on.doc.keys.intern(DATA);
        Address::block(block)
            .then(Step::Key(data))
            .then(Step::Cell(row as u32, column as u32))
    }

    #[track_caller]
    fn agree(&self, step: &str) {
        let (on, off) = (order(&self.on), order(&self.off));
        assert_eq!(on.len(), off.len(), "{step}: formulas");
        for ((at, a), (_, b)) in on.iter().zip(&off) {
            assert_eq!(a, b, "{step}: {at:?} level and cycle");
        }
        let (formulas, _) = self.on.doc.readers_inside(None);
        for at in formulas {
            let (a, b) = (self.on.doc.result(&at).unwrap(), self.off.doc.result(&at).unwrap());
            assert_eq!(a.stale, b.stale, "{step}: {at:?} stale");
            assert!(
                crate::same::same_value(&a.value, &b.value),
                "{step}: {at:?} is {:?} with stand-ins, {:?} without",
                a.value,
                b.value
            );
        }
    }
}

fn finish(s: &mut Sheet) {
    for _ in 0..1_000_000 {
        if s.doc.continue_run(&s.functions).done {
            return;
        }
    }
    panic!("the run never ends");
}

fn run(seed: u64, steps: u64) -> usize {
    let mut random = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let mut pair = Pair::new();
    let mut records = Vec::new();
    let mut cycles = 0;
    for step in 0..steps {
        let slices = (random.chance(40)).then(|| random.below(30) + 1);
        pair.on.doc.calc.steps = slices;
        pair.off.doc.calc.steps = slices;
        let block = if random.chance(85) { pair.on.sheet } else { pair.other };
        let (row, column) = (random.below(ROWS), random.below(COLUMNS));
        let kind = random.below(100);
        let mut operations = Vec::new();
        if kind < 20 {
            operations.push(Operation::SetValue {
                at: pair.cell(block, row, column),
                value: Value::number(random.below(9) as f64),
            });
        } else if kind < 45 {
            let (shape, offset) = (random.below(16), random.below(5) as i64 - 2);
            let text = text(&mut random, shape, offset, row, column);
            operations.push(Operation::SetFormula {
                at: pair.cell(block, row, column),
                text,
            });
        } else if kind < 75 {
            // A fill down or across, with a step: one group.
            let (shape, offset) = (random.below(16), random.below(5) as i64 - 2);
            let (down, by, length) = (random.chance(70), random.below(3) + 1, random.below(9) + 2);
            let fixed = text(&mut random, shape, offset, row, column);
            for k in 0..length {
                let (r, c) = if down {
                    (row + k * by, column)
                } else {
                    (row, column + k * by)
                };
                if r >= ROWS || c >= COLUMNS {
                    break;
                }
                let text = if shape >= 12 {
                    fixed.clone()
                } else {
                    formula(shape, offset, r, c, "Other")
                };
                let at = pair.cell(block, r, c);
                operations.push(Operation::SetFormula { at, text });
            }
        } else if kind < 84 {
            operations.push(Operation::SetValue {
                at: pair.cell(block, row, column),
                value: Value::Empty,
            });
        } else if kind < 93 {
            let axis = if random.chance(65) { Axis::Rows } else { Axis::Columns };
            let at = if axis == Axis::Rows { row } else { column } as u32;
            let count = random.below(2) as u32 + 1;
            operations.push(if random.chance(50) {
                Operation::InsertLines { block, axis, at, count }
            } else {
                Operation::DeleteLines { block, axis, at, count }
            });
        } else if let Some((a, b)) = records.pop() {
            pair.on.doc.undo(&a, &pair.on.functions).unwrap();
            pair.off.doc.undo(&b, &pair.off.functions).unwrap();
        }
        if !operations.is_empty() {
            let transaction = Transaction::new(operations);
            let b = pair.off.doc.apply(transaction.clone(), &pair.off.functions);
            let a = pair.on.doc.apply(transaction, &pair.on.functions);
            assert_eq!(a.is_ok(), b.is_ok(), "seed {seed} step {step}: apply");
            if let (Ok(a), Ok(b)) = (a, b) {
                records.push((a.record, b.record));
                if records.len() > 20 {
                    records.remove(0);
                }
            }
        }
        // Sometimes a few slices, sometimes the whole run, sometimes none:
        // the next edit cancels what is left.
        if slices.is_some() {
            if random.chance(50) {
                for _ in 0..random.below(4) {
                    pair.on.doc.continue_run(&pair.on.functions);
                    pair.off.doc.continue_run(&pair.off.functions);
                }
            } else {
                finish(&mut pair.on);
                finish(&mut pair.off);
            }
        }
        pair.agree(&format!("seed {seed} step {step}"));
        cycles += pair.on.doc.calc.marks.cycles.iter().filter(|c| !c.is_empty()).count();
    }
    cycles
}

#[test]
fn stand_ins_order_as_plain_readers_do() {
    let total: u64 = std::env::var("ORDER_FUZZ")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(2_000);
    let per = 250;
    let mut cycles = 0;
    for seed in 0..total.div_ceil(per) {
        cycles += run(seed + 1, per.min(total - seed * per));
    }
    assert!(total < 500 || cycles > 0, "no cycle was met");
}

/// A fixed range read by a fill, and the fill's own cells in it: one cycle,
/// the same as without stand-ins; the stand-in's ids are gone afterwards.
#[test]
fn a_fill_reading_its_own_fixed_range_is_one_cycle() {
    let mut pair = Pair::new();
    for s in [&mut pair.on, &mut pair.off] {
        for row in 1..=12 {
            s.put(&format!("B{row}"), &format!("{row}"));
        }
        for row in 1..=6 {
            s.put(&format!("C{row}"), "=TESTSUM($B$1:$B$12)");
        }
        s.put("B4", "=C2");
        s.put("D1", "=C6+1");
        s.recalc();
    }
    pair.agree("first run");
    let (on, _) = (order(&pair.on), ());
    let c2 = pair.on.at("C2");
    assert!(!on[&c2].1.is_empty(), "C2 is in a cycle");
    let capacity = pair.on.doc.calc.graph.capacity();
    assert!(pair.on.doc.calc.marks.visits_len() <= capacity);
}
