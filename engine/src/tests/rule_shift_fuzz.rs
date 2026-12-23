//! R152: validation rules against a reference. Random rules with formulas
//! on random cells and lines of two Grids, then random line inserts. An
//! insert adds only empty lines, so a cell's own rule reads what it read
//! before: each such cell, where it moved to, passes or fails as it did.
//! Some steps delete a line instead.
//! Every check after every step is held to a fresh recalculation, and
//! undoing every step gives the first checks back.
//!
//! R239: a Table's calculated field reads both Grids. An insert leaves its
//! results as they are, every step gives what a fresh recalculation gives,
//! and a row added after the steps is calculated like the others.
//!
//! `RULE_FUZZ=<documents>` sets the number of documents (default 200).

use std::collections::BTreeMap;

use super::line_validations::{check, rule};
use super::recalc::functions;
use super::undo_fuzz::Random;
use super::wire::Page;
use crate::lines::Axis;
use crate::*;

const SIZE: u32 = 6;
const LIMITS: [&str; 6] = ["=$A1", "=B2", "=C1", "=Beta!$A$1", "=TESTSUM($A$1:B3)", "=$B$2"];

/// Every check in the top corner of both Grids, by block and cell.
fn checks(page: &Page, blocks: &[BlockId], size: u32) -> BTreeMap<(BlockId, u32, u32), String> {
    let mut out = BTreeMap::new();
    for &block in blocks {
        for row in 0..size {
            for column in 0..size {
                out.insert((block, row, column), check(page, &page.cell(block, row, column)));
            }
        }
    }
    out
}

fn fresh(page: &Page, blocks: &[BlockId], size: u32) -> BTreeMap<(BlockId, u32, u32), String> {
    let mut doc = page.engine.document().clone();
    doc.invalidate();
    doc.recalc(&functions());
    let mut out = BTreeMap::new();
    for &block in blocks {
        for row in 0..size {
            for column in 0..size {
                let at = page.cell(block, row, column);
                let shown = match doc.check(&at) {
                    Ok(Some(checked)) => match checked.passes {
                        Some(true) => "pass".to_string(),
                        Some(false) => "fail".to_string(),
                        None => "unchecked".to_string(),
                    },
                    Ok(None) => "none".to_string(),
                    Err(error) => format!("{error:?}"),
                };
                out.insert((block, row, column), shown);
            }
        }
    }
    out
}

fn document(random: &mut Random) -> (Page, Vec<BlockId>) {
    let mut page = Page::new();
    let mut blocks = Vec::new();
    for name in ["Sheet", "Beta"] {
        let mut cells = Vec::new();
        for row in 0..SIZE {
            for column in 0..SIZE {
                if random.below(3) > 0 {
                    cells.push((row, column, (random.below(20) as i64 - 5).to_string()));
                }
            }
        }
        let cells: Vec<(u32, u32, &str)> = cells.iter().map(|(r, c, t)| (*r, *c, t.as_str())).collect();
        blocks.push(page.grid(name, &cells));
    }
    let rules: Vec<ValidationId> = (0..3)
        .map(|_| {
            let limit = LIMITS[random.below(LIMITS.len() as u64) as usize];
            rule(&mut page, &[("allow", "decimal"), ("op", "at_least"), ("value", limit)])
        })
        .collect();
    let mut operations = Vec::new();
    for _ in 0..8 {
        let block = blocks[random.below(2) as usize];
        let validation = Some(rules[random.below(3) as usize]);
        let (row, column) = (
            random.below(u64::from(SIZE)) as u32,
            random.below(u64::from(SIZE)) as u32,
        );
        operations.push(if random.chance(4) {
            let data = page.engine.document().keys().id("data").unwrap();
            Operation::SetLineValidation {
                at: Address::block(block).then(Step::Key(data)),
                axis: if random.chance(2) { Axis::Rows } else { Axis::Columns },
                line: row,
                validation,
            }
        } else {
            Operation::SetValidation {
                at: page.cell(block, row, column),
                validation,
            }
        });
    }
    page.apply(operations);
    (page, blocks)
}

/// `Sums`, a Table with two rows whose field Total is calculated from the
/// Grids.
fn sums(page: &mut Page, random: &mut Random) -> Address {
    let block = page.grid("Sums", &[]);
    let table = Address::block(block).then(Step::Key(page.data));
    let new = Table::new(&["Qty", "Total"]).unwrap();
    let row = |random: &mut Random| random.below(u64::from(SIZE)) + 1;
    let text = match random.below(3) {
        0 => format!("=Sheet!A{}+Beta!$B${}", row(random), row(random)),
        1 => format!("=TESTSUM(Sheet!A{}:C6)+[@Qty]", row(random)),
        _ => format!("=Beta!C{}*2", row(random)),
    };
    page.apply(vec![
        Operation::SetProperty {
            at: table.clone(),
            slot: Slot::new(new.into()),
        },
        Operation::SetFieldFormula {
            table: table.clone(),
            field: FieldId(1),
            text: Some(text),
        },
        add_row(&table),
        add_row(&table),
    ]);
    table
}

fn add_row(table: &Address) -> Operation {
    Operation::InsertRows {
        table: table.clone(),
        at: 0,
        rows: vec![vec![Slot::empty(), Slot::empty()]],
    }
}

/// What the Total of each row shows.
fn totals(doc: &Document, table: &Address, rows: u32) -> Vec<String> {
    (0..rows)
        .map(|row| {
            let at = table.clone().then(Step::Field(FieldId(1), row));
            match doc.result(&at).map(|read| read.value) {
                Ok(Value::Error(error)) => error.kind.model_name().to_string(),
                other => format!("{other:?}"),
            }
        })
        .collect()
}

#[test]
fn r152_inserts_keep_every_check_and_match_a_fresh_recalculation() {
    let documents: u64 = std::env::var("RULE_FUZZ")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(200);
    let mut splits = 0;
    for seed in 1..=documents {
        let mut random = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let (mut page, blocks) = document(&mut random);
        let table = sums(&mut page, &mut random);
        let first = checks(&page, &blocks, SIZE + 3);
        let mut records = Vec::new();
        for step in 0..4 {
            let block = blocks[random.below(2) as usize];
            let axis = if random.chance(2) { Axis::Rows } else { Axis::Columns };
            let at = random.below(u64::from(SIZE)) as u32;
            let rules = page.engine.document().validations().len();
            let before = checks(&page, &blocks, SIZE + 3 + step);
            let held: std::collections::BTreeSet<(BlockId, u32, u32)> = before
                .keys()
                .filter(|&&(owner, row, column)| {
                    let at = page.cell(owner, row, column);
                    page.engine
                        .document()
                        .peek(&at)
                        .is_some_and(|slot| slot.validation.is_some())
                })
                .copied()
                .collect();
            // One step in four deletes a line: then only the fresh
            // recalculation is the reference.
            let deleting = random.chance(4);
            let summed = totals(page.engine.document(), &table, 2);
            let changes = page.apply(vec![if deleting {
                Operation::DeleteLines {
                    block,
                    axis,
                    at,
                    count: 1,
                }
            } else {
                Operation::InsertLines {
                    block,
                    axis,
                    at,
                    count: 1,
                }
            }]);
            splits += page.engine.document().validations().len() - rules;
            records.push(changes.record);
            let now = totals(page.engine.document(), &table, 2);
            if !deleting {
                assert_eq!(
                    now, summed,
                    "seed {seed} step {step}: a calculated field after an insert"
                );
            }
            let mut again = page.engine.document().clone();
            again.invalidate();
            again.recalc(&functions());
            assert_eq!(
                now,
                totals(&again, &table, 2),
                "seed {seed} step {step}: a calculated field"
            );
            let after = checks(&page, &blocks, SIZE + 4 + step);
            for (&(owner, row, column), shown) in &before {
                // A whole line's rule keeps its relative parts across the
                // line, so a cell it checks may read another cell now: only
                // cells holding their own rule are held to reading the same.
                if deleting || !held.contains(&(owner, row, column)) {
                    continue;
                }
                let moved = |line: u32| if line >= at { line + 1 } else { line };
                let (r, c) = if owner == block {
                    if axis == Axis::Rows {
                        (moved(row), column)
                    } else {
                        (row, moved(column))
                    }
                } else {
                    (row, column)
                };
                assert_eq!(
                    after.get(&(owner, r, c)),
                    Some(shown),
                    "seed {seed} step {step}: {axis:?} insert at {at}, cell ({row}, {column}) of {owner:?}"
                );
            }
            let want = fresh(&page, &blocks, SIZE + 4 + step);
            let wrong: Vec<String> = after
                .iter()
                .filter(|(key, shown)| want.get(key) != Some(shown))
                .map(|(key, shown)| format!("{key:?}: {shown}, fresh {:?}", want.get(key)))
                .collect();
            assert!(
                wrong.is_empty(),
                "seed {seed} step {step}: {axis:?} insert at {at} in {block:?}: stale checks {wrong:?}"
            );
        }
        records.push(page.apply(vec![add_row(&table)]).record);
        let now = totals(page.engine.document(), &table, 3);
        assert_eq!(now[0], now[1], "seed {seed}: a row added after the steps");
        // Takes the print, which checks each cell against its field.
        super::fingerprint::fingerprint(page.engine.document_mut());
        for record in records.into_iter().rev() {
            page.send(Request::Undo(record));
        }
        let undone = checks(&page, &blocks, SIZE + 3);
        let want = fresh(&page, &blocks, SIZE + 3);
        let stale: Vec<String> = undone
            .iter()
            .filter(|(key, shown)| want.get(key) != Some(shown))
            .map(|(key, shown)| format!("{key:?}: {shown}, fresh {:?}", want.get(key)))
            .collect();
        assert!(stale.is_empty(), "seed {seed}: stale after undo {stale:?}");
        let lost: Vec<String> = undone
            .iter()
            .filter(|(key, shown)| first.get(key) != Some(shown))
            .map(|(key, shown)| format!("{key:?}: {shown}, first {:?}", first.get(key)))
            .collect();
        assert!(lost.is_empty(), "seed {seed}: undo {lost:?}");
    }
    assert!(splits > 0, "no rule split in {documents} documents");
}
